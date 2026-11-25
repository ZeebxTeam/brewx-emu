//! The handset-era controls: `IMenuCtl` (menu, soft keys, list, icon view), `IStatic` and
//! `ITextCtl`. On a phone they were the OEM's widgets, drawn in the handset's look; games that
//! use them leave the whole first screen to them, so without behaviour here the game boots into
//! a blank screen waiting for a selection that cannot happen.
//!
//! The look is ours (one font, fixed colors): `SetStyle` and `SetColors` are accepted and
//! ignored. `ITextCtl` shows its text but does not take input yet.

use super::legacy::Legacy;
use super::{EVT_KEY, Halt, Machine, avk};
use crate::cpu::{CpuBackend, CpuError};
use crate::video::{self, Rect, Rgb};

/// `EVT_COMMAND` (`AEE.h`): what a menu sends its applet when an item is chosen, with the item
/// ID in `wParam` and the item's data in `dwParam`.
const EVT_COMMAND: u32 = 0x200;
/// `MP_WRAPSCROLL` (`AEEMenu.h`): moving past the last item goes back to the first.
const MP_WRAPSCROLL: u32 = 0x0001_0000;
/// `MP_NO_REDRAW`: the game redraws the control itself.
const MP_NO_REDRAW: u32 = 0x0008_0000;
/// Longest label or text block read from the guest.
const MAX_LABEL: usize = 4096;
const MAX_ITEMS: usize = 1024;

const LINE: i32 = video::FONT_ASCENT + video::FONT_DESCENT + 2;
const PAPER: Rgb = Rgb::WHITE;
const INK: Rgb = Rgb::BLACK;
const HIGHLIGHT: Rgb = Rgb::new(0, 0, 128);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A vertical list: also what the list and icon view classes get for now.
    Menu,
    /// One row at the bottom of the screen, moved with left and right.
    SoftKey,
    Static,
    Text,
}

#[derive(Debug, Clone)]
struct Item {
    id: u16,
    text: String,
    data: u32,
}

#[derive(Debug, Clone)]
pub(super) struct Control {
    kind: Kind,
    rect: Rect,
    active: bool,
    properties: u32,
    title: String,
    items: Vec<Item>,
    selected: usize,
    /// `IMENUCTL_EnableCommand`: whether choosing an item sends `EVT_COMMAND`.
    commands: bool,
    text: Vec<u16>,
    /// The heap copy `ITEXTCTL_GetTextPtr` handed out, freed when the text changes.
    text_ptr: u32,
}

impl Machine {
    /// The state behind a control object just created for `clsid`, if the class is a control.
    pub(super) fn new_control(&mut self, object: u32, iface: Legacy, clsid: u32) {
        let screen = self.screen.bounds();
        let (kind, rect) = match iface {
            // The low byte tells the four `IMenuCtl` classes apart in both ClassID generations.
            Legacy::MenuCtl if clsid & 0xff == 0x01 => (
                Kind::SoftKey,
                Rect {
                    y: screen.h - LINE - 2,
                    h: LINE + 2,
                    ..screen
                },
            ),
            Legacy::MenuCtl => (Kind::Menu, screen),
            Legacy::Static => (Kind::Static, screen),
            Legacy::TextCtl => (Kind::Text, screen),
            _ => return,
        };
        self.controls.insert(
            object,
            Control {
                kind,
                rect,
                active: false,
                properties: 0,
                title: String::new(),
                items: Vec::new(),
                selected: 0,
                commands: true,
                text: Vec::new(),
                text_ptr: 0,
            },
        );
    }

    pub(super) fn control_method(&mut self, name: &str) -> Result<Option<u32>, Halt> {
        let this = self.arg(0)?;
        let Some(kind) = self.controls.get(&this).map(|c| c.kind) else {
            return Ok(None);
        };
        let (a1, a2, a3) = (self.arg(1)?, self.arg(2)?, self.arg(3)?);
        let menu = matches!(kind, Kind::Menu | Kind::SoftKey);
        let value = match name {
            // boolean HandleEvent(IControl *, AEEEvent evt, uint16 wp, uint32 dwp)
            "HandleEvent" => u32::from(self.control_event(this, a1, a2 & 0xffff)?),
            "Redraw" => {
                self.control_draw(this);
                1
            }
            "SetActive" => {
                let control = self.control(this);
                control.active = a1 & 0xff != 0;
                if control.properties & MP_NO_REDRAW == 0 {
                    self.control_draw(this);
                }
                0
            }
            "IsActive" => u32::from(self.control(this).active),
            "SetRect" => {
                if let Some(rect) = self.read_rect(a1)? {
                    self.control(this).rect = rect;
                }
                0
            }
            "GetRect" => {
                if a1 != 0 {
                    let bytes = self.control(this).rect.to_bytes();
                    self.cpu.write_mem(a1, &bytes)?;
                }
                0
            }
            "SetProperties" => {
                self.control(this).properties = a1;
                0
            }
            "GetProperties" => self.control(this).properties,
            "Reset" => {
                let control = self.control(this);
                control.active = false;
                control.items.clear();
                control.selected = 0;
                control.title.clear();
                control.text.clear();
                0
            }
            // boolean SetTitle(po, const char *pszResFile, uint16 wResID, AECHAR *pText)
            "SetTitle" if kind != Kind::Static => {
                let title = self.label(a1, a2 as u16, a3)?;
                self.control(this).title = title;
                1
            }
            // The handset's look is not emulated: one style, one palette.
            "SetStyle" | "SetColors" if menu => 0,

            // boolean AddItem(po, const char *pszResFile, uint16 wResID, uint16 nItemID,
            //                 AECHAR *pText, uint32 lData)
            "AddItem" if menu => {
                let (text, data) = (self.arg(4)?, self.arg(5)?);
                let text = self.label(a1, a2 as u16, text)?;
                self.add_item(this, a3 as u16, text, data)
            }
            // boolean AddItemEx(po, CtlAddItem *): { const AECHAR *pText; IImage *pImage;
            //   const char *pszResImage; const char *pszResText; uint16 wText, wFont, wImage,
            //   wItemID; uint32 dwData; }
            "AddItemEx" if menu && a1 != 0 => {
                let mut b = [0u8; 28];
                self.cpu.read_mem(a1, &mut b)?;
                let word = |at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
                let half = |at: usize| u16::from_le_bytes([b[at], b[at + 1]]);
                let text = self.label(word(12), half(16), word(0))?;
                self.add_item(this, half(22), text, word(24))
            }
            // boolean GetItemData(po, uint16 nItemID, uint32 *plData)
            "GetItemData" if menu => {
                let data = self.item(this, a1).map(|i| i.data);
                if let Some(data) = data {
                    self.write_out(a2, data)?;
                }
                u32::from(data.is_some())
            }
            "DeleteItem" if menu => {
                let control = self.control(this);
                let before = control.items.len();
                control.items.retain(|i| u32::from(i.id) != a1 & 0xffff);
                control.selected = control.selected.min(control.items.len().saturating_sub(1));
                u32::from(control.items.len() != before)
            }
            "DeleteAll" if menu => {
                let control = self.control(this);
                control.items.clear();
                control.selected = 0;
                1
            }
            "SetSel" if menu => {
                let control = self.control(this);
                if let Some(at) = control
                    .items
                    .iter()
                    .position(|i| u32::from(i.id) == a1 & 0xffff)
                {
                    control.selected = at;
                }
                if control.active && control.properties & MP_NO_REDRAW == 0 {
                    self.control_draw(this);
                }
                0
            }
            "GetSel" if menu => {
                let control = self.control(this);
                control
                    .items
                    .get(control.selected)
                    .map_or(0, |i| u32::from(i.id))
            }
            "EnableCommand" if menu => {
                self.control(this).commands = a1 & 0xff != 0;
                0
            }
            // boolean SetItemText(po, uint16 nItemID, const char *pszResFile, uint16 wResID,
            //                     AECHAR *pText)
            "SetItemText" if menu => {
                let text = self.label(a2, a3 as u16, self.arg(4)?)?;
                let control = self.control(this);
                match control
                    .items
                    .iter_mut()
                    .find(|i| u32::from(i.id) == a1 & 0xffff)
                {
                    Some(item) => {
                        item.text = text;
                        1
                    }
                    None => 0,
                }
            }
            "GetItemCount" if menu => self.control(this).items.len() as u32,
            "GetItemID" if menu => self
                .control(this)
                .items
                .get(a1 as usize)
                .map_or(0, |i| u32::from(i.id)),

            // boolean SetText(IStatic *, AECHAR *pTitle, AECHAR *pText, AEEFont fntTitle,
            //                 AEEFont fntText)
            "SetText" if kind == Kind::Static => {
                let title = String::from_utf16_lossy(&self.units(a1, MAX_LABEL)?);
                let text = self.units(a2, MAX_LABEL)?;
                let control = self.control(this);
                control.title = title;
                control.text = text;
                1
            }
            "IsScrollable" if kind == Kind::Static => 0,

            // boolean SetText(ITextCtl *, const AECHAR *psz, int cch): cch < 0 means "all".
            "SetText" if kind == Kind::Text => {
                let limit = usize::try_from(a2 as i32)
                    .unwrap_or(MAX_LABEL)
                    .min(MAX_LABEL);
                let text = self.units(a1, limit)?;
                self.set_control_text(this, text);
                1
            }
            // boolean GetText(ITextCtl *, AECHAR *pBuffer, int nMaxChars)
            "GetText" if kind == Kind::Text => {
                if a1 == 0 || a2 == 0 {
                    0
                } else {
                    let text = self.control(this).text.clone();
                    let fits = text.len().min(a2 as usize - 1);
                    let bytes: Vec<u8> = text[..fits]
                        .iter()
                        .chain(&[0])
                        .flat_map(|u| u.to_le_bytes())
                        .collect();
                    self.cpu.write_mem(a1, &bytes)?;
                    1
                }
            }
            // AECHAR *GetTextPtr(ITextCtl *): the control's own buffer, valid until it changes.
            "GetTextPtr" if kind == Kind::Text => {
                if self.control(this).text_ptr == 0 {
                    let text = self.control(this).text.clone();
                    let bytes: Vec<u8> = text
                        .iter()
                        .chain(&[0])
                        .flat_map(|u| u.to_le_bytes())
                        .collect();
                    let ptr = self.heap.alloc(bytes.len() as u32).unwrap_or(0);
                    if ptr != 0 {
                        self.cpu.write_mem(ptr, &bytes)?;
                    }
                    self.control(this).text_ptr = ptr;
                }
                self.control(this).text_ptr
            }
            "SetMaxSize" | "SetSoftKeyMenu" | "EnableCommand" if kind == Kind::Text => 0,
            _ => return Ok(None),
        };
        Ok(Some(value))
    }

    fn control(&mut self, this: u32) -> &mut Control {
        self.controls
            .get_mut(&this)
            .expect("checked by control_method")
    }

    fn item(&mut self, this: u32, id: u32) -> Option<Item> {
        self.control(this)
            .items
            .iter()
            .find(|i| u32::from(i.id) == id & 0xffff)
            .cloned()
    }

    fn add_item(&mut self, this: u32, id: u16, text: String, data: u32) -> u32 {
        let control = self.control(this);
        if control.items.len() >= MAX_ITEMS {
            return 0;
        }
        control.items.push(Item { id, text, data });
        1
    }

    fn set_control_text(&mut self, this: u32, text: Vec<u16>) {
        let old = std::mem::take(&mut self.control(this).text_ptr);
        if old != 0 {
            self.heap.free(old);
        }
        self.control(this).text = text;
    }

    /// A label given the BREW way: the text itself, or else a string resource.
    fn label(&mut self, file: u32, id: u16, text: u32) -> Result<String, Halt> {
        let units = if text != 0 {
            self.units(text, MAX_LABEL)?
        } else if file != 0 {
            self.res_string(file, id)?.unwrap_or_default()
        } else {
            Vec::new()
        };
        Ok(String::from_utf16_lossy(&units))
    }

    /// `AECHAR` text up to the terminator or `limit` characters; empty for a null pointer.
    fn units(&self, addr: u32, limit: usize) -> Result<Vec<u16>, CpuError> {
        if addr == 0 {
            return Ok(Vec::new());
        }
        let mut units = self.wstr(addr)?;
        units.truncate(limit);
        Ok(units)
    }

    /// A key for an active menu: moves the selection or chooses the item. `true` when the
    /// control took the event, which is what the game's handler returns to BREW.
    fn control_event(&mut self, this: u32, event: u32, key: u32) -> Result<bool, Halt> {
        let control = self.control(this);
        let (previous, next) = match control.kind {
            Kind::Menu => (avk::UP, avk::DOWN),
            Kind::SoftKey => (avk::LEFT, avk::RIGHT),
            Kind::Static | Kind::Text => return Ok(false),
        };
        if !control.active || event != EVT_KEY || control.items.is_empty() {
            return Ok(false);
        }
        let (count, wrap) = (control.items.len(), control.properties & MP_WRAPSCROLL != 0);
        if key == previous {
            control.selected = match control.selected {
                0 if wrap => count - 1,
                at => at.saturating_sub(1),
            };
        } else if key == next {
            control.selected = match control.selected + 1 {
                at if at < count => at,
                _ if wrap => 0,
                _ => count - 1,
            };
        } else if key == avk::SELECT {
            let item = control.items[control.selected].clone();
            if control.commands {
                // Delivered after the current event, not inside it: the command handler is
                // free to reset or release this very control.
                let event = [EVT_COMMAND, u32::from(item.id), item.data];
                self.schedule_with(0, self.handle_event, self.applet, &event);
            }
            return Ok(true);
        } else {
            return Ok(false);
        }
        if self.control(this).properties & MP_NO_REDRAW == 0 {
            self.control_draw(this);
        }
        Ok(true)
    }

    /// Draws the control on the screen and counts a frame, as the handset's control did with
    /// its own `IDISPLAY_Update`.
    fn control_draw(&mut self, this: u32) {
        let Some(control) = self.controls.get(&this).cloned() else {
            return;
        };
        let clip = self.screen.bounds();
        let Some(area) = control.rect.intersect(clip) else {
            return;
        };
        let screen = &mut self.screen;
        screen.fill_rect(area, PAPER, clip);
        let mut y = area.y;
        if !control.title.is_empty() && control.kind != Kind::SoftKey {
            let x = area.x + (area.w - video::text_width(&control.title)).max(0) / 2;
            screen.draw_text(&control.title, x, y + 1, INK, area);
            y += LINE;
            screen.fill_rect(Rect { y, h: 1, ..area }, INK, area);
            y += 2;
        }
        match control.kind {
            Kind::Menu => {
                let visible = ((area.y + area.h - y) / LINE).max(1) as usize;
                // Scroll just enough to keep the selection on screen.
                let first = control.selected.saturating_sub(visible - 1);
                for (at, item) in control.items.iter().enumerate().skip(first).take(visible) {
                    let row = Rect { y, h: LINE, ..area };
                    let chosen = at == control.selected && control.active;
                    if chosen {
                        screen.fill_rect(row, HIGHLIGHT, area);
                    }
                    let ink = if chosen { PAPER } else { INK };
                    screen.draw_text(&item.text, area.x + 3, y + 1, ink, area);
                    y += LINE;
                }
            }
            Kind::SoftKey => {
                let count = control.items.len().max(1) as i32;
                for (at, item) in control.items.iter().enumerate() {
                    let cell = Rect {
                        x: area.x + area.w * at as i32 / count,
                        w: area.w / count,
                        ..area
                    };
                    let chosen = at == control.selected && control.active;
                    screen.fill_rect(cell, if chosen { HIGHLIGHT } else { PAPER }, area);
                    let x = cell.x + (cell.w - video::text_width(&item.text)).max(0) / 2;
                    let ink = if chosen { PAPER } else { INK };
                    screen.draw_text(&item.text, x, cell.y + 2, ink, area);
                }
            }
            Kind::Static | Kind::Text => {
                let text = String::from_utf16_lossy(&control.text);
                let columns = (area.w / video::FONT_ADVANCE).max(1) as usize;
                for line in wrap(&text, columns) {
                    if y + LINE > area.y + area.h {
                        break;
                    }
                    screen.draw_text(&line, area.x + 1, y + 1, INK, area);
                    y += LINE;
                }
            }
        }
        self.report.updates += 1;
    }
}

/// Breaks `text` into lines of at most `columns` characters, at spaces when there is one.
fn wrap(text: &str, columns: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split(' ') {
            let mut word: Vec<char> = word.chars().collect();
            let needed = line.chars().count() + usize::from(!line.is_empty()) + word.len();
            if needed > columns && !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            // A word longer than the line is cut where the line ends.
            while word.len() > columns {
                lines.push(word.drain(..columns).collect());
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.extend(word);
        }
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::wrap;

    #[test]
    fn wraps_at_spaces_and_cuts_long_words() {
        assert_eq!(wrap("um dois tres", 7), ["um dois", "tres"]);
        assert_eq!(wrap("abcdefgh ij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap("a\n\nb", 10), ["a", "", "b"]);
    }
}
