//! Application delegate methods winit does not implement (macOS): quitting asks the application
//! first, as closing a window does, and opening the running application again tells it.

use std::ffi::{CStr, CString};
use std::path::PathBuf;
use std::sync::OnceLock;

use objc2::encode::Encode;
use objc2::ffi;
use objc2::runtime::{AnyObject, Bool, Imp, Sel};
use objc2::{class, msg_send, sel};

type Callback = OnceLock<Box<dyn Fn() + Send + Sync>>;
type OpenPathsCallback = OnceLock<Box<dyn Fn(Vec<PathBuf>) + Send + Sync>>;

/// Called instead of terminating.
static QUIT: Callback = OnceLock::new();
/// Called when the application is opened again, such as from the Dock.
static REOPEN: Callback = OnceLock::new();
/// Called when macOS asks the application to open files or folders.
static OPEN_PATHS: OpenPathsCallback = OnceLock::new();
/// Called when the screens or their work areas change.
static SCREENS: Callback = OnceLock::new();

/// `NSApplicationTerminateReply`.
const TERMINATE_CANCEL: usize = 0;
const TERMINATE_NOW: usize = 1;

/// Four-character codes of the quit Apple event and its reason (`kAEQuitReason`).
const CORE_EVENT_CLASS: u32 = u32::from_be_bytes(*b"aevt");
const QUIT_APPLICATION: u32 = u32::from_be_bytes(*b"quit");
const QUIT_REASON: u32 = u32::from_be_bytes(*b"why?");

/// Reasons the system quits applications as a session ends: log out, restart or shut down, with
/// or without its confirmation dialog, and quit all.
const SESSION_END: [u32; 7] = [
    u32::from_be_bytes(*b"logo"),
    u32::from_be_bytes(*b"rlgo"),
    u32::from_be_bytes(*b"rrst"),
    u32::from_be_bytes(*b"rest"),
    u32::from_be_bytes(*b"rsdn"),
    u32::from_be_bytes(*b"shut"),
    u32::from_be_bytes(*b"quia"),
];

type ShouldTerminate = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> usize;
type ShouldReopen = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, Bool) -> Bool;
type OpenMany = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject);
type OpenOne = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject) -> Bool;
type Notified = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject);

/// `NSApplicationDelegateReplySuccess`.
const DELEGATE_REPLY_SUCCESS: usize = 0;

/// Adds `applicationShouldTerminate:`, `applicationShouldHandleReopen:hasVisibleWindows:`,
/// `application:openURLs:`, `application:openFiles:`, and `application:openFile:` to the
/// application delegate.
///
/// The reply to a quit cannot wait for the application: while it waits, the system runs a run
/// loop mode in which winit dispatches no events. So the quit is cancelled and `quit` decides
/// whether to exit. A logout, restart or shutdown terminates at once, since cancelling it would
/// stop the system's quit, with a message that the application interrupted it, even when the
/// application agrees. Call on the main thread after the event loop is built.
pub(crate) fn handle_app_events(
    quit: impl Fn() + Send + Sync + 'static,
    reopen: impl Fn() + Send + Sync + 'static,
    open_paths: impl Fn(Vec<PathBuf>) + Send + Sync + 'static,
) {
    if QUIT.set(Box::new(quit)).is_err()
        || REOPEN.set(Box::new(reopen)).is_err()
        || OPEN_PATHS.set(Box::new(open_paths)).is_err()
    {
        return;
    }
    let reopen_types = CString::new(format!("{}@:@{}", Bool::ENCODING, Bool::ENCODING));
    let open_one_types = CString::new(format!("{}@:@@", Bool::ENCODING));
    // SAFETY: on the main thread. The signatures and their encodings (the return type, self,
    // _cmd, then the arguments) match the delegate methods, and every function pointer uses
    // `extern "C-unwind"` like `Imp`.
    unsafe {
        let terminate = std::mem::transmute::<ShouldTerminate, Imp>(should_terminate);
        add_to_delegate(sel!(applicationShouldTerminate:), terminate, c"Q@:@");
        let reopen = std::mem::transmute::<ShouldReopen, Imp>(should_reopen);
        let selector = sel!(applicationShouldHandleReopen:hasVisibleWindows:);
        add_to_delegate(selector, reopen, &reopen_types.expect("no interior nul"));
        let open_urls = std::mem::transmute::<OpenMany, Imp>(open_urls);
        add_to_delegate(sel!(application:openURLs:), open_urls, c"v@:@@");
        let open_files = std::mem::transmute::<OpenMany, Imp>(open_files);
        add_to_delegate(sel!(application:openFiles:), open_files, c"v@:@@");
        let open_file = std::mem::transmute::<OpenOne, Imp>(open_file);
        add_to_delegate(
            sel!(application:openFile:),
            open_file,
            &open_one_types.expect("no interior nul"),
        );
    }
}

/// Calls `changed` when screens are connected, removed or rearranged, or the menu bar or the Dock
/// changes their work areas, as the system tells the application delegate through
/// `applicationDidChangeScreenParameters:`. Call on the main thread after the event loop is built.
pub(crate) fn watch_screens(changed: impl Fn() + Send + Sync + 'static) {
    if SCREENS.set(Box::new(changed)).is_err() {
        return;
    }
    // SAFETY: on the main thread; `Notified`, like `Imp`, is an `extern "C-unwind"` function
    // pointer, matching the method's encoding: no return value, self, _cmd and the notification.
    unsafe {
        let screens = std::mem::transmute::<Notified, Imp>(screens_changed);
        add_to_delegate(
            sel!(applicationDidChangeScreenParameters:),
            screens,
            c"v@:@",
        );
    }
}

/// Adds the method `imp` with the type encoding `types` to the class of the application
/// delegate. Adding fails and changes nothing if the class already implements the method.
///
/// # Safety
///
/// On the main thread, with `imp` matching `types`.
unsafe fn add_to_delegate(selector: Sel, imp: Imp, types: &CStr) {
    // SAFETY: on the main thread, as the caller ensures; the delegate is null-checked and its
    // class is valid.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let delegate: *mut AnyObject = msg_send![app, delegate];
        if delegate.is_null() {
            return;
        }
        let class = ffi::object_getClass(delegate);
        ffi::class_addMethod(class.cast_mut(), selector, imp, types.as_ptr());
    }
}

extern "C-unwind" fn screens_changed(_: *mut AnyObject, _: Sel, _: *mut AnyObject) {
    if let Some(changed) = SCREENS.get() {
        changed();
    }
}

/// Lets the system go on as usual: it shows the windows that are open.
extern "C-unwind" fn should_reopen(_: *mut AnyObject, _: Sel, _: *mut AnyObject, _: Bool) -> Bool {
    if let Some(reopen) = REOPEN.get() {
        reopen();
    }
    Bool::YES
}

unsafe fn nsstring_to_path(string: *mut AnyObject) -> Option<PathBuf> {
    if string.is_null() {
        return None;
    }
    let utf8: *const std::ffi::c_char = unsafe { msg_send![string, UTF8String] };
    if utf8.is_null() {
        return None;
    }
    let text = unsafe { CStr::from_ptr(utf8) }.to_str().ok()?;
    (!text.is_empty()).then(|| PathBuf::from(text))
}

extern "C-unwind" fn open_urls(_: *mut AnyObject, _: Sel, _: *mut AnyObject, urls: *mut AnyObject) {
    if urls.is_null() {
        return;
    }
    let mut paths = Vec::new();
    // SAFETY: AppKit passes an `NSArray<NSURL *>` on the main thread.
    unsafe {
        let count: usize = msg_send![urls, count];
        for i in 0..count {
            let url: *mut AnyObject = msg_send![urls, objectAtIndex: i];
            if url.is_null() {
                continue;
            }
            let is_file: Bool = msg_send![url, isFileURL];
            if is_file.as_bool() {
                let path: *mut AnyObject = msg_send![url, path];
                if let Some(path) = nsstring_to_path(path) {
                    paths.push(path);
                }
            }
        }
    }
    if !paths.is_empty() {
        if let Some(cb) = OPEN_PATHS.get() {
            cb(paths);
        }
    }
}

extern "C-unwind" fn open_files(
    _: *mut AnyObject,
    _: Sel,
    app: *mut AnyObject,
    files: *mut AnyObject,
) {
    let mut paths = Vec::new();
    if !files.is_null() {
        // SAFETY: AppKit passes an `NSArray<NSString *>` on the main thread.
        unsafe {
            let count: usize = msg_send![files, count];
            for i in 0..count {
                let file: *mut AnyObject = msg_send![files, objectAtIndex: i];
                if let Some(path) = nsstring_to_path(file) {
                    paths.push(path);
                }
            }
        }
    }
    if !paths.is_empty() {
        if let Some(cb) = OPEN_PATHS.get() {
            cb(paths);
        }
    }
    if !app.is_null() {
        unsafe {
            let _: () = msg_send![app, replyToOpenOrPrint: DELEGATE_REPLY_SUCCESS];
        }
    }
}

extern "C-unwind" fn open_file(
    _: *mut AnyObject,
    _: Sel,
    _: *mut AnyObject,
    file: *mut AnyObject,
) -> Bool {
    if let Some(path) = unsafe { nsstring_to_path(file) } {
        if let Some(cb) = OPEN_PATHS.get() {
            cb(vec![path]);
        }
    }
    Bool::YES
}

extern "C-unwind" fn should_terminate(_: *mut AnyObject, _: Sel, _: *mut AnyObject) -> usize {
    match QUIT.get() {
        Some(request) if !quit_reason().is_some_and(|reason| SESSION_END.contains(&reason)) => {
            request();
            TERMINATE_CANCEL
        }
        _ => TERMINATE_NOW,
    }
}

/// The reason of the quit Apple event being handled. `None` for Command + Q and the Quit menu item,
/// which send no event, and for the Dock, whose event gives no reason.
///
/// Applications read the reason as an attribute of type `typeType`, though the headers call it a
/// parameter: both are read, and an enumerated value is accepted too.
fn quit_reason() -> Option<u32> {
    // SAFETY: AppKit calls the delegate on the main thread; every returned object is
    // null-checked before use and only read during this call.
    unsafe {
        let manager: *mut AnyObject =
            msg_send![class!(NSAppleEventManager), sharedAppleEventManager];
        let event: *mut AnyObject = msg_send![manager.as_ref()?, currentAppleEvent];
        let event = event.as_ref()?;
        let class: u32 = msg_send![event, eventClass];
        let id: u32 = msg_send![event, eventID];
        if class != CORE_EVENT_CLASS || id != QUIT_APPLICATION {
            return None;
        }
        let mut reason: *mut AnyObject =
            msg_send![event, attributeDescriptorForKeyword: QUIT_REASON];
        if reason.is_null() {
            reason = msg_send![event, paramDescriptorForKeyword: QUIT_REASON];
        }
        let reason = reason.as_ref()?;
        let code: u32 = msg_send![reason, typeCodeValue];
        let code = if code == 0 {
            msg_send![reason, enumCodeValue]
        } else {
            code
        };
        (code != 0).then_some(code)
    }
}
