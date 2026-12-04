//! Password generator. Uses the OS random generator with rejection sampling, so every character of the chosen
//! alphabet is equally likely; at least one character of each chosen kind is included.

use serde::Deserialize;
use ts_rs::TS;
use zeroize::Zeroizing;

use crate::{crypto, Result, VaultError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GeneratorOptions {
    pub length: u32,
    pub lowercase: bool,
    pub uppercase: bool,
    pub digits: bool,
    pub symbols: bool,
    /// Leave out characters that look alike (0 O o 1 l I |).
    pub avoid_ambiguous: bool,
}

impl Default for GeneratorOptions {
    fn default() -> Self {
        Self { length: 20, lowercase: true, uppercase: true, digits: true, symbols: true, avoid_ambiguous: true }
    }
}

const SYMBOLS: &str = "!#$%&()*+,-./:;<=>?@[]^_{|}~";
const AMBIGUOUS: &str = "0Oo1lI|";

/// A uniformly random index below `n` (n ≤ 256).
fn index(n: usize) -> usize {
    let limit = 256 - (256 % n); // reject the top values that would bias the result
    loop {
        let b = crypto::random::<1>()[0] as usize;
        if b < limit {
            return b % n;
        }
    }
}

pub fn generate(o: &GeneratorOptions) -> Result<Zeroizing<String>> {
    if !(8..=128).contains(&o.length) {
        return Err(VaultError::Invalid { field: "length", message: "8–128 characters".into() });
    }
    let keep = |c: &char| !o.avoid_ambiguous || !AMBIGUOUS.contains(*c);
    let mut sets: Vec<Vec<char>> = vec![];
    for (on, chars) in [
        (o.lowercase, ('a'..='z').collect::<String>()),
        (o.uppercase, ('A'..='Z').collect()),
        (o.digits, ('0'..='9').collect()),
        (o.symbols, SYMBOLS.to_string()),
    ] {
        if on {
            sets.push(chars.chars().filter(keep).collect());
        }
    }
    if sets.is_empty() {
        return Err(VaultError::Invalid { field: "kinds", message: "choose at least one kind of character".into() });
    }
    let all: Vec<char> = sets.concat();
    let mut out: Vec<char> = sets.iter().map(|s| s[index(s.len())]).collect();
    while out.len() < o.length as usize {
        out.push(all[index(all.len())]);
    }
    // Fisher–Yates, so the guaranteed characters are not always first.
    for i in (1..out.len()).rev() {
        out.swap(i, index(i + 1));
    }
    let s = Zeroizing::new(out.iter().collect::<String>());
    out.iter_mut().for_each(|c| *c = '\0');
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_kinds_and_errors() {
        for len in [8, 20, 64, 128] {
            let o = GeneratorOptions { length: len, ..Default::default() };
            let p = generate(&o).unwrap();
            assert_eq!(p.chars().count(), len as usize);
            assert!(p.chars().any(|c| c.is_ascii_lowercase()));
            assert!(p.chars().any(|c| c.is_ascii_uppercase()));
            assert!(p.chars().any(|c| c.is_ascii_digit()));
            assert!(p.chars().any(|c| SYMBOLS.contains(c)));
            assert!(!p.chars().any(|c| AMBIGUOUS.contains(c)));
        }
        let digits = GeneratorOptions {
            lowercase: false,
            uppercase: false,
            symbols: false,
            avoid_ambiguous: false,
            length: 12,
            digits: true,
        };
        assert!(generate(&digits).unwrap().chars().all(|c| c.is_ascii_digit()));
        assert!(generate(&GeneratorOptions { length: 7, ..Default::default() }).is_err());
        assert!(generate(&GeneratorOptions {
            lowercase: false,
            uppercase: false,
            digits: false,
            symbols: false,
            ..Default::default()
        })
        .is_err());
    }

    #[test]
    fn roughly_uniform() {
        // 10 digits, 20 000 draws: each digit should appear about 2 000 times.
        let o = GeneratorOptions {
            length: 100,
            lowercase: false,
            uppercase: false,
            symbols: false,
            avoid_ambiguous: false,
            digits: true,
        };
        let mut counts = [0u32; 10];
        for _ in 0..200 {
            for c in generate(&o).unwrap().chars() {
                counts[c.to_digit(10).unwrap() as usize] += 1;
            }
        }
        assert!(counts.iter().all(|&n| (1700..2300).contains(&n)), "{counts:?}");
        assert_ne!(generate(&o).unwrap(), generate(&o).unwrap());
    }
}
