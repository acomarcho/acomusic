use super::*;
use std::sync::atomic::{AtomicU8, Ordering::SeqCst};

/// A list that counts how often it was read. The read takes a while, as on a Mac.
macro_rules! certs {
    ($read:expr) => {{
        static READS: AtomicU8 = AtomicU8::new(0);
        static CERTS: Certs = Certs::new(|| {
            std::thread::sleep(Duration::from_millis(50));
            let n = READS.fetch_add(1, SeqCst) + 1;
            ($read)(n)
        });
        (&CERTS, &READS)
    }};
}

fn settle(certs: &Certs) {
    while certs.state().reading { std::thread::sleep(Duration::from_millis(1)) }
}

fn age(certs: &Certs) { certs.state().read_at = SystemTime::now().checked_sub(OLD + Duration::from_secs(1)); }

#[test]
fn requests_during_the_first_read_wait_for_that_one() {
    let (certs, reads) = certs!(|n| Some(vec![n]));
    certs.refresh();
    let asked: Vec<_> = (0..9).map(|_| std::thread::spawn(|| certs.get())).collect();
    for one in asked { assert_eq!(one.join().unwrap().as_deref(), Some(&vec![1])) }
    assert_eq!(reads.load(SeqCst), 1);
}

#[test]
fn an_old_list_is_used_while_a_new_one_is_read() {
    let (certs, reads) = certs!(|n| Some(vec![n]));
    certs.refresh();
    certs.get();
    age(certs);
    for _ in 0..5 { assert_eq!(certs.get().as_deref(), Some(&vec![1])) }
    settle(certs);
    assert_eq!(certs.get().as_deref(), Some(&vec![2]));
    assert_eq!(reads.load(SeqCst), 2);
}

#[test]
fn a_failed_read_leaves_no_list_and_is_tried_again_later() {
    let (certs, reads) = certs!(|n| (n != 2).then(|| vec![n]));
    certs.refresh();
    certs.get();
    certs.refresh();
    settle(certs);
    // Nobody waits here, or every request would be slower than without all this.
    assert_eq!(certs.get(), None);
    assert_eq!(reads.load(SeqCst), 2);
    age(certs);
    certs.get();
    settle(certs);
    assert_eq!(certs.get().as_deref(), Some(&vec![3]));
}

#[test]
fn a_refused_list_is_asked_without_once_and_read_again() {
    let (certs, reads) = certs!(|n| Some(vec![n]));
    certs.refresh();
    let asked = Mutex::new(vec![]);
    let refuse_all = |list: &[u8]| { asked.lock().unwrap().push(list.to_vec()); None::<()> };
    assert_eq!(certs.ask(refuse_all), None);
    assert_eq!(*asked.lock().unwrap(), [vec![1], vec![]]);
    settle(certs);
    assert_eq!(reads.load(SeqCst), 2);
    // Any other answer stands, also a bad one.
    assert_eq!(certs.ask(|list| Some((list.to_vec(), "no network"))), Some((vec![2], "no network")));
    settle(certs);
    assert_eq!(reads.load(SeqCst), 2);
}

#[test]
fn without_a_read_nobody_waits() {
    let (certs, reads) = certs!(|n| Some(vec![n]));
    assert_eq!(certs.get(), None);
    assert_eq!(reads.load(SeqCst), 0);
}
