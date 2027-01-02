// Ask the Lipstick compositor (system D-Bus) which PID is on top.
// Returns None when D-Bus is unavailable, Some(0/-1) on home, or Some(pid).
use std::ffi::{c_char, c_int, c_void, CString};
use std::ptr;
use std::sync::OnceLock;

const RTLD_NOW: c_int = 2;
const DBUS_BUS_SYSTEM: c_int = 1;
const DBUS_TYPE_INT32: c_int = b'i' as c_int;

#[repr(C)]
struct DBusError {
    name: *const c_char,
    message: *const c_char,
    dummy: u32,
    padding1: *mut c_void,
}

struct Fns {
    bus_get_private: unsafe extern "C" fn(c_int, *mut DBusError) -> *mut c_void,
    conn_set_exit: unsafe extern "C" fn(*mut c_void, c_int),
    msg_new: unsafe extern "C" fn(*const c_char, *const c_char, *const c_char, *const c_char) -> *mut c_void,
    send_with_reply: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, *mut DBusError) -> *mut c_void,
    msg_iter_init: unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int,
    iter_arg_type: unsafe extern "C" fn(*mut c_void) -> c_int,
    iter_get_basic: unsafe extern "C" fn(*mut c_void, *mut c_void),
    msg_unref: unsafe extern "C" fn(*mut c_void),
    conn_close: unsafe extern "C" fn(*mut c_void),
    conn_unref: unsafe extern "C" fn(*mut c_void),
    error_free: unsafe extern "C" fn(*mut DBusError),
}

extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

fn load() -> Option<Fns> {
    unsafe {
        let lib = CString::new("libdbus-1.so.3").ok()?;
        let handle = dlopen(lib.as_ptr(), RTLD_NOW);
        if handle.is_null() { return None; }
        unsafe fn sym<T: Copy>(h: *mut c_void, name: &str) -> Option<T> {
            let n = CString::new(name).ok()?;
            let p = dlsym(h, n.as_ptr());
            if p.is_null() { None } else { Some(std::mem::transmute_copy(&p)) }
        }
        let fns = Fns {
            bus_get_private: sym(handle, "dbus_bus_get_private")?,
            conn_set_exit: sym(handle, "dbus_connection_set_exit_on_disconnect")?,
            msg_new: sym(handle, "dbus_message_new_method_call")?,
            send_with_reply: sym(handle, "dbus_connection_send_with_reply_and_block")?,
            msg_iter_init: sym(handle, "dbus_message_iter_init")?,
            iter_arg_type: sym(handle, "dbus_message_iter_get_arg_type")?,
            iter_get_basic: sym(handle, "dbus_message_iter_get_basic")?,
            msg_unref: sym(handle, "dbus_message_unref")?,
            conn_close: sym(handle, "dbus_connection_close")?,
            conn_unref: sym(handle, "dbus_connection_unref")?,
            error_free: sym(handle, "dbus_error_free")?,
        };
        // libdbus stays mapped for the lifetime of the process.
        let _ = handle;
        Some(fns)
    }
}

fn fns() -> Option<&'static Fns> {
    static INSTANCE: OnceLock<Option<Fns>> = OnceLock::new();
    INSTANCE.get_or_init(load).as_ref()
}

pub fn topmost_pid() -> Option<i32> {
    let fns = fns()?;
    unsafe {
        let mut err = DBusError { name: ptr::null(), message: ptr::null(), dummy: 0, padding1: ptr::null_mut() };
        let conn = (fns.bus_get_private)(DBUS_BUS_SYSTEM, &mut err);
        if conn.is_null() {
            (fns.error_free)(&mut err);
            return None;
        }
        (fns.conn_set_exit)(conn, 0);
        let dest = CString::new("org.nemomobile.compositor").ok()?;
        let path = CString::new("/").ok()?;
        let iface = CString::new("org.nemomobile.compositor").ok()?;
        let method = CString::new("privateTopmostWindowProcessId").ok()?;
        let msg = (fns.msg_new)(dest.as_ptr(), path.as_ptr(), iface.as_ptr(), method.as_ptr());
        if msg.is_null() {
            (fns.conn_close)(conn);
            (fns.conn_unref)(conn);
            return None;
        }
        let reply = (fns.send_with_reply)(conn, msg, 200, &mut err);
        (fns.msg_unref)(msg);
        let mut result = None;
        if !reply.is_null() {
            let mut iter = [0u64; 16];
            let ip = iter.as_mut_ptr() as *mut c_void;
            if (fns.msg_iter_init)(reply, ip) != 0 && (fns.iter_arg_type)(ip) == DBUS_TYPE_INT32 {
                let mut v: i32 = 0;
                (fns.iter_get_basic)(ip, &mut v as *mut i32 as *mut c_void);
                result = Some(v);
            }
            (fns.msg_unref)(reply);
        } else {
            (fns.error_free)(&mut err);
        }
        (fns.conn_close)(conn);
        (fns.conn_unref)(conn);
        result
    }
}

pub fn is_foreground(self_pid: u32) -> bool {
    match topmost_pid() {
        Some(pid) => pid == self_pid as i32,
        // If compositor D-Bus is unavailable, do not freeze the UI.
        None => true,
    }
}
