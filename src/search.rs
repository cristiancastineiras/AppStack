//! Finding applications by name as someone types, and ordering names as Explorer does.

use std::cmp::Ordering;

/// Lowercase without the accents of Latin letters, so `Menú` is found by typing `menu`.
fn fold(character: char) -> char {
    let lower = character.to_lowercase().next().unwrap_or(character);
    match lower {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'ď' => 'd',
        'è'..='ë' | 'ē' | 'ę' | 'ě' => 'e',
        'ğ' => 'g',
        'ì'..='ï' | 'ī' | 'ı' => 'i',
        'ł' => 'l',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ř' => 'r',
        'ś' | 'ş' | 'š' | 'ș' => 's',
        'ť' | 'ț' => 't',
        'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

/// How well a name answers a query, lower first, or None when some word of it is not found.
/// The start of the name wins, then the start of a word, then initials (`vsc` for Visual Studio
/// Code), then anywhere.
pub fn rank(name: &str, query: &str) -> Option<u32> {
    let characters: Vec<char> = name.chars().collect();
    let folded: Vec<char> = characters.iter().copied().map(fold).collect();
    // A word starts after anything that is not a letter or digit, and at the capitals of names
    // written together, such as OneDrive.
    let words: Vec<usize> = (0..characters.len())
        .filter(|&index| {
            characters[index].is_alphanumeric()
                && (index == 0
                    || !characters[index - 1].is_alphanumeric()
                    || (characters[index].is_uppercase() && characters[index - 1].is_lowercase()))
        })
        .collect();
    let initials: Vec<char> = words.iter().map(|&index| folded[index]).collect();
    let mut worst = None;
    for word in query.split_whitespace() {
        let word: Vec<char> = word.chars().map(fold).collect();
        let found = if folded.starts_with(&word) {
            0
        } else if words
            .iter()
            .any(|&index| folded[index..].starts_with(&word))
        {
            1
        } else if word.len() > 1 && initials.starts_with(&word) {
            2
        } else if folded.windows(word.len()).any(|part| part == word) {
            3
        } else {
            return None;
        };
        worst = worst.max(Some(found));
    }
    worst
}

/// Orders names as Explorer does: ignoring case and accents, and numbers by their value, so
/// `Report 9` comes before `Report 10`.
pub fn natural(first: &str, second: &str) -> Ordering {
    let (mut left, mut right) = (
        first.chars().map(fold).peekable(),
        second.chars().map(fold).peekable(),
    );
    loop {
        let order = match (left.peek(), right.peek()) {
            (Some(a), Some(b)) if a.is_ascii_digit() && b.is_ascii_digit() => {
                let number = |characters: &mut dyn FnMut() -> Option<char>| {
                    let mut digits = String::new();
                    while let Some(digit) = characters() {
                        if !(digits.is_empty() && digit == '0') {
                            digits.push(digit);
                        }
                    }
                    digits
                };
                let a = number(&mut || left.next_if(char::is_ascii_digit));
                let b = number(&mut || right.next_if(char::is_ascii_digit));
                a.len().cmp(&b.len()).then(a.cmp(&b))
            }
            (Some(_), Some(_)) => left.next().cmp(&right.next()),
            // Equal but for case, accents or leading zeros: any fixed order will do.
            (None, None) => return first.cmp(second),
            (a, b) => return a.is_some().cmp(&b.is_some()),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn better_matches_rank_first_and_every_word_has_to_match() {
        let order = ["Code", "Visual Studio Code", "Barcode", "Notepad"];
        let ranks: Vec<_> = order.iter().map(|name| rank(name, "code")).collect();
        assert_eq!(ranks, [Some(0), Some(1), Some(3), None]);
        assert_eq!(rank("Visual Studio Code", "vsc"), Some(2));
        assert_eq!(rank("Visual Studio Code", "stu vis"), Some(1));
        assert_eq!(rank("Visual Studio Code", "vis paint"), None);
        assert_eq!(rank("OneDrive", "drive"), Some(1));
        assert_eq!(rank("Configuración", "CONFIGURACION"), Some(0));
        assert_eq!(rank("Anything", "  "), None);
        assert_eq!(rank("", "a"), None);
    }

    #[test]
    fn numbers_order_by_value_and_the_order_is_total() {
        let mut names = [
            "report 10.pdf",
            "Report 9.pdf",
            "árbol",
            "zeta",
            "report 009.pdf",
            "Arbol 2",
            "report",
            "",
        ];
        names.sort_by(|a, b| natural(a, b));
        assert_eq!(
            names,
            [
                "",
                "árbol",
                "Arbol 2",
                "report",
                "Report 9.pdf",
                "report 009.pdf",
                "report 10.pdf",
                "zeta",
            ]
        );
        for a in names {
            for b in names {
                assert_eq!(natural(a, b), natural(b, a).reverse());
                assert_eq!(natural(a, b) == Ordering::Equal, a == b);
            }
        }
    }
}
