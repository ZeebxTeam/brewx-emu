//! The window and taskbar icon, set from C++ (`cpp/app_icon.cpp`).

#[cxx_qt::bridge]
pub mod ffi {
    unsafe extern "C++" {
        include!("app_icon.h");
        /// Needs the `QGuiApplication` to exist.
        #[cxx_name = "brewxSetWindowIcon"]
        fn set_window_icon();
    }
}
