//! Emoji with search words, for the launcher's picker.

pub const EMOJI: &[(&str, &str)] = &[
    ("😀", "grinning smile happy"), ("😃", "smiley happy joy"), ("😄", "smile happy laugh"), ("😁", "grin beaming"), ("😆", "laughing lol"),
    ("😅", "sweat smile relief"), ("🤣", "rofl rolling laughing"), ("😂", "joy tears laughing lol"), ("🙂", "slight smile"), ("🙃", "upside down silly"),
    ("😉", "wink"), ("😊", "blush smile happy"), ("😇", "innocent halo angel"), ("🥰", "love hearts adore"), ("😍", "heart eyes love"),
    ("🤩", "star struck wow"), ("😘", "kiss blow"), ("😋", "yum tasty delicious"), ("😛", "tongue playful"), ("😜", "wink tongue crazy"),
    ("🤪", "zany crazy"), ("🤔", "thinking hmm"), ("🤨", "raised eyebrow suspicious"), ("😐", "neutral meh"), ("😑", "expressionless"),
    ("😶", "no mouth speechless"), ("🙄", "eye roll whatever"), ("😏", "smirk"), ("😬", "grimace awkward"), ("😌", "relieved calm"),
    ("😔", "pensive sad"), ("😪", "sleepy tired"), ("😴", "sleeping zzz"), ("😷", "mask sick"), ("🤒", "fever sick ill"),
    ("🤯", "mind blown exploding"), ("🥳", "party celebrate birthday"), ("😎", "cool sunglasses"), ("🤓", "nerd geek"), ("🧐", "monocle inspect"),
    ("😕", "confused"), ("😟", "worried"), ("😮", "open mouth wow surprised"), ("😲", "astonished shocked"), ("🥺", "pleading puppy eyes please"),
    ("😢", "cry sad tear"), ("😭", "sob crying loud"), ("😱", "scream fear"), ("😤", "triumph huff frustrated"), ("😡", "angry mad rage"),
    ("🤬", "cursing swearing"), ("💀", "skull dead"), ("💩", "poop"), ("🤡", "clown"), ("👻", "ghost boo"),
    ("👽", "alien"), ("🤖", "robot bot"), ("😺", "cat smile"), ("🙈", "see no evil monkey"), ("🙏", "pray please thanks folded hands"),
    ("👍", "thumbs up like yes ok"), ("👎", "thumbs down dislike no"), ("👌", "ok perfect"), ("✌️", "victory peace"), ("🤞", "fingers crossed luck"),
    ("🤝", "handshake deal"), ("👏", "clap applause"), ("🙌", "raised hands celebrate hooray"), ("👋", "wave hi hello bye"), ("💪", "muscle strong flex"),
    ("👀", "eyes look see"), ("🧠", "brain smart"), ("👑", "crown king queen"), ("💯", "hundred perfect score"), ("🔥", "fire lit hot"),
    ("✨", "sparkles magic shiny"), ("⭐", "star"), ("🌟", "glowing star"), ("⚡", "zap lightning fast"), ("💥", "boom collision"),
    ("❤️", "heart love red"), ("🧡", "orange heart"), ("💛", "yellow heart"), ("💚", "green heart"), ("💙", "blue heart"),
    ("💜", "purple heart"), ("🖤", "black heart"), ("🤍", "white heart"), ("💔", "broken heart"), ("💕", "two hearts love"),
    ("✅", "check done yes tick"), ("❌", "cross no wrong x"), ("⚠️", "warning caution"), ("❓", "question"), ("❗", "exclamation important"),
    ("💡", "idea bulb light"), ("📌", "pin pushpin"), ("📎", "paperclip attach"), ("🔗", "link chain"), ("🔒", "lock locked secure"),
    ("🔑", "key password"), ("🔔", "bell notification"), ("🔕", "mute bell silent"), ("📣", "megaphone announce"), ("🎉", "tada party celebrate"),
    ("🎊", "confetti"), ("🎁", "gift present"), ("🎂", "birthday cake"), ("🏆", "trophy win award"), ("🥇", "gold medal first"),
    ("🎯", "target bullseye goal"), ("🚀", "rocket launch ship"), ("🛠️", "tools build fix"), ("⚙️", "gear settings"), ("🐛", "bug"),
    ("💻", "laptop computer"), ("🖥️", "desktop monitor"), ("⌨️", "keyboard"), ("🖱️", "mouse"), ("📱", "phone mobile"),
    ("📷", "camera photo"), ("🎥", "movie camera video"), ("🎵", "music note"), ("🎧", "headphones music"), ("🎮", "game controller gaming"),
    ("📚", "books study read"), ("📝", "memo note write"), ("📅", "calendar date"), ("⏰", "alarm clock time"), ("⏳", "hourglass wait"),
    ("📦", "package box ship"), ("📈", "chart up growth"), ("📉", "chart down"), ("💰", "money bag"), ("💸", "money wings spend"),
    ("☕", "coffee tea"), ("🍕", "pizza"), ("🍔", "burger"), ("🍟", "fries"), ("🍜", "noodles ramen"),
    ("🍣", "sushi"), ("🍩", "donut"), ("🍪", "cookie"), ("🍰", "cake shortcake"), ("🍎", "apple fruit"),
    ("🍌", "banana"), ("🥑", "avocado"), ("🍺", "beer"), ("🍷", "wine"), ("🥤", "drink soda"),
    ("☀️", "sun sunny"), ("🌙", "moon night"), ("☁️", "cloud"), ("🌧️", "rain"), ("⛈️", "storm thunder"),
    ("❄️", "snow cold"), ("🌈", "rainbow"), ("🌊", "wave ocean sea"), ("🌸", "cherry blossom flower"), ("🌻", "sunflower"),
    ("🌲", "tree evergreen"), ("🍀", "clover luck"), ("🐶", "dog puppy"), ("🐱", "cat kitty"), ("🦊", "fox"),
    ("🐼", "panda"), ("🐧", "penguin"), ("🦄", "unicorn"), ("🐝", "bee"), ("🦋", "butterfly"),
    ("🏠", "home house"), ("🏢", "office building"), ("✈️", "airplane travel flight"), ("🚗", "car drive"), ("🚲", "bicycle bike"),
    ("🗺️", "map"), ("🏖️", "beach holiday"), ("⛰️", "mountain hills"), ("🇮🇳", "india flag"), ("🏳️", "white flag"),
    ("➡️", "right arrow"), ("⬅️", "left arrow"), ("⬆️", "up arrow"), ("⬇️", "down arrow"), ("🔄", "repeat refresh sync"),
    ("➕", "plus add"), ("➖", "minus"), ("✖️", "multiply times"), ("➗", "divide"), ("♾️", "infinity"),
];

/// Emoji matching every word of the query, best (name starts with it) first.
pub fn search(q: &str) -> Vec<&'static str> {
    let q = q.trim().trim_start_matches(':').to_lowercase();
    if q.is_empty() {
        return EMOJI.iter().map(|e| e.0).collect();
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut hits: Vec<(u8, &'static str)> = EMOJI
        .iter()
        .filter(|(_, names)| words.iter().all(|w| names.split(' ').any(|n| n.starts_with(w))))
        .map(|(e, names)| (if names.starts_with(words[0]) { 0 } else { 1 }, *e))
        .collect();
    hits.sort_by_key(|h| h.0);
    hits.into_iter().map(|h| h.1).collect()
}

/// The first search word of an emoji ("thumbs up like yes ok" -> "thumbs up").
pub fn name(e: &str) -> String {
    EMOJI.iter().find(|x| x.0 == e).map(|x| x.1.split(' ').take(2).collect::<Vec<_>>().join(" ")).unwrap_or_default()
}

/// Text snippets: built-ins plus the user's own in %APPDATA%\Monet\snippets.json.
pub mod snippets {
    use std::path::PathBuf;

    pub fn path() -> Option<PathBuf> {
        Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Monet").join("snippets.json"))
    }

    const DEFAULTS: &str = r#"{
  "shrug": "¯\\_(ツ)_/¯",
  "tableflip": "(╯°□°)╯︵ ┻━┻",
  "check": "✓",
  "arrow": "→",
  "degree": "°"
}
"#;

    /// Creates the file with a few examples the first time it is opened.
    pub fn ensure_file() -> Option<PathBuf> {
        let p = path()?;
        if !p.exists() {
            let _ = std::fs::create_dir_all(p.parent()?);
            let _ = std::fs::write(&p, DEFAULTS);
        }
        Some(p)
    }

    /// Key and expanded text, the live ones (date, time) first.
    pub fn all() -> Vec<(String, String)> {
        let (year, month, day) = crate::live::today();
        let months = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
        let mut out = vec![
            ("date".to_owned(), format!("{day} {} {year}", months[(month as usize).clamp(1, 12) - 1])),
            ("iso".to_owned(), format!("{year:04}-{month:02}-{day:02}")),
            ("time".to_owned(), crate::ui::clock_now()),
        ];
        let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_else(|| DEFAULTS.to_owned());
        if let Ok(map) = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&text) {
            for (k, v) in map {
                if let Some(s) = v.as_str() {
                    out.push((k, s.to_owned()));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn find() {
        assert_eq!(super::search("thumbs")[0], "👍");
        assert_eq!(super::search(":fire")[0], "🔥");
        assert!(super::search("heart").len() > 5);
        assert!(super::search("zzzqqq").is_empty());
        assert_eq!(super::name("👍"), "thumbs up");
    }
}
