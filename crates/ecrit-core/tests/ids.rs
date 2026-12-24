// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::HashSet;

use ecrit_core::{DraftId, ParaId, SessionId};

#[test]
fn a_hundred_thousand_random_ids_all_differ() {
    let ids: HashSet<ParaId> = (0..100_000).map(|_| ParaId::random()).collect();
    assert_eq!(ids.len(), 100_000);
}

#[test]
fn the_text_form_is_32_lowercase_hex_characters_and_reads_back() {
    for number in [
        0,
        1,
        0xabc,
        u128::MAX,
        0x0123_4567_89ab_cdef_0123_4567_89ab_cdef,
    ] {
        let id = ParaId::from_u128(number);
        let text = id.to_string();
        assert_eq!(text.len(), 32);
        assert!(text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        assert_eq!(text.parse(), Ok(id));
        assert_eq!(id.as_u128(), number);
    }
    for _ in 0..1_000 {
        let id = ParaId::random();
        assert_eq!(id.to_string().parse(), Ok(id));
    }
    let draft = DraftId::random();
    assert_eq!(draft.to_string().parse(), Ok(draft));
    let session = SessionId::random();
    assert_eq!(session.to_string().parse(), Ok(session));
}

#[test]
fn bad_text_is_refused() {
    let bad = [
        "",
        "0",
        "0123456789abcdef0123456789abcde",
        "0123456789abcdef0123456789abcdef0",
        "0123456789ABCDEF0123456789ABCDEF",
        "+123456789abcdef0123456789abcdef",
        " 123456789abcdef0123456789abcdef",
        "0123456789abcdeg0123456789abcdef",
        "01234567-89ab-cdef-0123-456789ab",
        "é123456789abcdef0123456789abcde",
    ];
    for text in bad {
        assert!(text.parse::<ParaId>().is_err(), "{text:?} was accepted");
    }
}
