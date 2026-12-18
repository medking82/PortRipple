// The trusted WebAuthn client enforces the origin. This layer limits operations.
use super::{V, field};
fn rp(v: Option<&V>) -> bool {
    matches!(v,Some(V::Text(s)) if !s.is_empty() && !s.contains('\0'))
}
pub fn allowed(paused: bool, cmd: u8, p: &[u8], next: bool) -> bool {
    match (cmd, p) {
        (0x86, b) => return b.len() == 8,
        (0x90, [4]) | (0x91, []) => return true,
        _ if paused => return false,
        (0x90, [8]) => return next,
        (0x83, [0, 3, 0, 0, ..]) => return true,
        (0x83, [0, 1 | 2, _, _, 0, ..]) => return p.len() >= 71,
        _ => {}
    }
    let (0x90, [op @ (1 | 2 | 6), body @ ..]) = (cmd, p) else {
        return false;
    };
    let Ok(v) = serde_cbor::from_slice::<V>(body) else {
        return false;
    };
    let at = |n| field(&v, V::Integer(n));
    match op {
        1 => {
            rp(at(2).and_then(|m| field(m, V::Text("id".into()))))
                && matches!(at(1),Some(V::Bytes(b)) if b.len()==32)
        }
        2 => rp(at(1)) && matches!(at(2),Some(V::Bytes(b)) if b.len()==32),
        6 => {
            // Reject ambiguous/duplicate keys before authorizing encrypted token requests.
            if serde_cbor::to_vec(&v).as_deref().ok() != Some(body) {
                return false;
            }
            match at(2) {
                Some(V::Integer(1 | 2)) => true,
                Some(V::Integer(9)) => matches!(at(9), Some(V::Integer(1..=3))) && rp(at(10)),
                _ => false,
            }
        }
        _ => false,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn request(op: u8, entries: &[(i128, V)]) -> Vec<u8> {
        let mut bytes = vec![op];
        bytes.extend(
            serde_cbor::to_vec(&V::Map(
                entries
                    .iter()
                    .map(|(n, v)| (V::Integer(*n), v.clone()))
                    .collect(),
            ))
            .unwrap(),
        );
        bytes
    }
    #[test]
    fn websites() {
        for host in [
            "example.org",
            "accounts.example.net",
            "localhost",
            "pam://test",
        ] {
            let id = V::Text(host.into());
            let hash = V::Bytes(vec![9; 32]);
            let register = request(
                1,
                &[
                    (1, hash.clone()),
                    (2, V::Map([(V::Text("id".into()), id.clone())].into())),
                ],
            );
            let login = request(2, &[(1, id), (2, hash)]);
            for msg in [login, register] {
                assert!(allowed(false, 0x90, &msg, false));
                assert!(!allowed(true, 0x90, &msg, false))
            }
        }
    }
    #[test]
    fn only_scoped_tokens() {
        for perm in 0..=255 {
            let msg = request(
                6,
                &[
                    (2, V::Integer(9)),
                    (9, V::Integer(perm)),
                    (10, V::Text("example.org".into())),
                ],
            );
            assert_eq!(allowed(false, 0x90, &msg, false), (1..=3).contains(&perm));
        }
        assert!(!allowed(false, 0x90, &[6, 0xa2, 2, 3, 2, 1], false));
        assert!(!allowed(false, 0x90, &[6, 0xa2, 2, 9, 9, 1], false));
    }
    #[test]
    fn management_denied() {
        for op in [7, 10, 11, 12, 13, 14, 0x40, 0x41] {
            assert!(!allowed(false, 0x90, &[op], true))
        }
        for sub in [3, 4, 5, 6, 7, 8, 10] {
            assert!(!allowed(
                false,
                0x90,
                &request(6, &[(2, V::Integer(sub))]),
                true
            ))
        }
        assert!(!allowed(false, 0x83, &[0, 0x12, 0, 0], false));
        assert!(!allowed(false, 0x90, &[8], false));
        assert!(allowed(false, 0x90, &[8], true));
        assert!(!allowed(true, 0x90, &[8], true));
    }
}
