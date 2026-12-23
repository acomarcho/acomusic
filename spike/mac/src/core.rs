//! The Blood core behind its C ABI (docs/CONTRACT.md). Blocking: call it off the UI thread.

unsafe extern "C" {
    fn pulse_call(req: *const u8, req_len: usize, out: *mut u8, out_len: usize) -> i64;
    fn blood_thread_enter() -> i32;
    fn blood_thread_leave();
    fn blood_last_trap_code() -> i32;
}

/// Sends one JSON request and returns the JSON reply.
pub fn call(req: &str) -> Result<String, String> {
    let mut out = vec![0u8; 16 * 1024];
    loop {
        // SAFETY: both buffers live across the call and `out` is not shared.
        let (n, trap) = unsafe {
            blood_thread_enter();
            let n = pulse_call(req.as_ptr(), req.len(), out.as_mut_ptr(), out.len());
            let trap = blood_last_trap_code();
            blood_thread_leave();
            (n, trap)
        };
        if trap != 0 {
            return Err(format!("Blood trap {trap}"));
        }
        if n >= 0 {
            out.truncate(n as usize);
            return String::from_utf8(out).map_err(|e| e.to_string());
        }
        out.resize(n.unsigned_abs() as usize, 0);
    }
}
