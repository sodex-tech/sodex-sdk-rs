use sodex_sdk::{Error, ErrorKind};
use std::collections::BTreeSet;

#[derive(Debug, PartialEq)]
enum Next {
    CorrectInput,
    WaitForRead(u64),
    InspectRejection,
    Reconcile(String),
    Diagnose,
}

fn next(error: &Error, read: bool) -> Next {
    if read && let Some(delay) = error.retry_after_seconds {
        return Next::WaitForRead(delay);
    }
    match error.kind {
        ErrorKind::InvalidInput => Next::CorrectInput,
        ErrorKind::BusinessRejected => Next::InspectRejection,
        ErrorKind::SubmissionUnknown => error
            .reference
            .clone()
            .map_or(Next::Diagnose, Next::Reconcile),
        _ => Next::Diagnose,
    }
}

fn replay() -> usize {
    let mut orders = BTreeSet::new();
    let submit = |orders: &mut BTreeSet<String>, id: &str| {
        assert!(orders.insert(id.to_owned()), "duplicate submission");
        Error::new(ErrorKind::SubmissionUnknown, "reply lost after acceptance").with_reference(id)
    };
    let mut limited = Error::new(ErrorKind::BusinessRejected, "HTTP 429");
    limited.retry_after_seconds = Some(3);
    for (error, read, expected) in [
        (
            Error::new(ErrorKind::InvalidInput, "quantity off step"),
            false,
            Next::CorrectInput,
        ),
        (limited, true, Next::WaitForRead(3)),
        (
            Error::new(ErrorKind::BusinessRejected, "insufficient balance"),
            false,
            Next::InspectRejection,
        ),
        (
            submit(&mut orders, "persisted-client-id"),
            false,
            Next::Reconcile("persisted-client-id".into()),
        ),
    ] {
        let decision = next(&error, read);
        assert_eq!(decision, expected);
        println!("{error} -> {decision:?}");
        if let Next::Reconcile(id) = decision {
            assert!(orders.contains(&id));
            println!("found original order {id}");
        }
    }
    orders.len()
}

fn main() {
    assert_eq!(replay(), 1);
}

#[test]
fn lost_response_never_resubmits() {
    assert_eq!(replay(), 1);
}
