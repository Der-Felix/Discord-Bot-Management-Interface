//! `format!` in der Sprache des Servers: `say!("Hallo {name}" | "Hello {name}")`.
//!
//! Deutsch und Englisch stehen im Quelltext, die anderen Sprachen in `src/discord/words`. Der
//! Compiler prueft so in jeder Sprache, ob die Platzhalter passen. Was dort fehlt, erscheint auf
//! Englisch.

use std::{collections::HashMap, fs, path::Path, sync::OnceLock};

use proc_macro::{Delimiter, Group, Literal, TokenStream, TokenTree};

/// Name in `Language` und Datei dazu.
const LANGUAGES: [(&str, &str); 9] = [
    ("Spanish", "es"),
    ("French", "fr"),
    ("Portuguese", "pt"),
    ("Russian", "ru"),
    ("Chinese", "zh"),
    ("Hindi", "hi"),
    ("Arabic", "ar"),
    ("Bengali", "bn"),
    ("Indonesian", "id"),
];

type Words = HashMap<String, String>;

fn words() -> &'static [Words] {
    static ALL: OnceLock<Vec<Words>> = OnceLock::new();
    ALL.get_or_init(|| {
        let root = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
        let read = |(_, code): &(&str, &str)| {
            let path = Path::new(&root).join(format!("src/discord/words/{code}.txt"));
            let text = fs::read_to_string(path).unwrap_or_default();
            let lines = text.lines().filter_map(|line| line.split_once('\t'));
            lines.map(|(de, own)| (plain(de), plain(own))).collect()
        };
        LANGUAGES.iter().map(read).collect()
    })
}

/// Loest `\n`, `\"` und `\\` auf. Ein Rueckstrich am Zeilenende verschluckt den Umbruch.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        match (c, rest.peek()) {
            ('\\', Some('n')) => {
                rest.next();
                out.push('\n');
            }
            ('\\', Some('\n' | '\r')) => while rest.next_if(|c| c.is_whitespace()).is_some() {},
            ('\\', _) => out.extend(rest.next()),
            _ => out.push(c),
        }
    }
    out
}

#[proc_macro]
pub fn say(input: TokenStream) -> TokenStream {
    let mut rest = input.into_iter();
    let (Some(TokenTree::Literal(german)), Some(TokenTree::Punct(bar)), Some(TokenTree::Literal(english))) =
        (rest.next(), rest.next(), rest.next())
    else {
        return r#"compile_error!("say!(\"Deutsch\" | \"Englisch\", Werte …)")"#.parse().unwrap();
    };
    if bar.as_char() != '|' {
        return r#"compile_error!("Zwischen den Sprachen steht ein |")"#.parse().unwrap();
    }
    let rest: TokenStream = rest.collect();
    let source = german.to_string().replace("\r\n", "\n");
    let key = plain(source.trim_matches('"'));
    let mut arms = TokenStream::new();
    let mut arm = |name: &str, text: Literal| {
        let head = format!("crate::discord::Language::{name} => ::std::format!");
        let mut inner = TokenStream::from(TokenTree::from(text));
        inner.extend(rest.clone());
        arms.extend(head.parse::<TokenStream>().unwrap());
        arms.extend([TokenTree::from(Group::new(Delimiter::Parenthesis, inner))]);
        arms.extend(",".parse::<TokenStream>().unwrap());
    };
    for ((name, _), words) in LANGUAGES.iter().zip(words()) {
        let text = match words.get(&key) {
            Some(own) => {
                let mut own = Literal::string(own);
                // Damit gelten Namen in geschweiften Klammern dort, wo der Aufruf steht.
                own.set_span(german.span());
                own
            }
            None => english.clone(),
        };
        arm(name, text);
    }
    arm("German", german);
    arm("English", english);
    let mut out: TokenStream = "match crate::discord::spoken()".parse().unwrap();
    out.extend([TokenTree::from(Group::new(Delimiter::Brace, arms))]);
    out
}
