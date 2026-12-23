//! Calls the Blood library over the C ABI.

unsafe extern "C" {
    fn spike_call(req: *const u8, req_len: usize, out: *mut u8, out_len: usize) -> i64;
}

/// Sends one request and returns the reply. Blocks while Blood is on the network.
pub fn call(req: &str) -> String {
    let mut out = vec![0u8; 64 * 1024];
    // SAFETY: both pointers are valid for the lengths passed and don't overlap.
    let n = unsafe { spike_call(req.as_ptr(), req.len(), out.as_mut_ptr(), out.len()) };
    let Ok(n) = usize::try_from(n) else { return "error: reply too long".into() };
    out.truncate(n);
    if out.is_empty() { "error: Blood trapped".into() } else { String::from_utf8_lossy(&out).into_owned() }
}
