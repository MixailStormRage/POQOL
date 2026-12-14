//! Parser for Path of Exile 2 `Client.txt` lines (EN + RU whispers, area join/leave, zones, AFK).

/// Direction of a trade whisper relative to the local player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TradeDirection {
    Incoming,
    Outgoing,
}

/// Parsed incoming or outgoing PoE 2 trade whisper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TradeWhisper {
    pub timestamp: String,
    pub direction: TradeDirection,
    pub player: String,
    pub item_name: String,
    pub price: String,
    pub league: String,
    pub stash_tab: Option<String>,
    pub stash_pos: Option<(u32, u32)>,
    pub raw_message: String,
}

/// Supported events streamed from `Client.txt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogEvent {
    TradeWhisper(TradeWhisper),
    PlayerJoinedArea { player: String },
    PlayerLeftArea { player: String },
    ZoneChanged { area: String },
    AfkStatusChanged { afk: bool },
}

/// Parses a single `Client.txt` log line into a [`LogEvent`], returning `None` for unrelated lines.
#[must_use]
pub fn parse_log_line(raw_line: &str) -> Option<LogEvent> {
    let line = raw_line.trim_end_matches(['\r', '\n']);
    if line.is_empty() {
        return None;
    }

    let timestamp = extract_timestamp(line);
    let body = line.split_once("] ").map(|(_, rest)| rest)?;

    if let Some(after_from) = body
        .strip_prefix("@From ")
        .or_else(|| body.strip_prefix("@От кого "))
    {
        return parse_whisper(timestamp, TradeDirection::Incoming, after_from)
            .map(LogEvent::TradeWhisper);
    }

    if let Some(after_to) = body
        .strip_prefix("@To ")
        .or_else(|| body.strip_prefix("@Кому "))
    {
        return parse_whisper(timestamp, TradeDirection::Outgoing, after_to)
            .map(LogEvent::TradeWhisper);
    }

    if let Some(sys) = body.strip_prefix(": ") {
        return parse_system_event(sys);
    }

    None
}

fn extract_timestamp(line: &str) -> String {
    let mut parts = line.split_whitespace();
    let Some(date) = parts.next() else {
        return String::new();
    };
    let Some(time) = parts.next() else {
        return String::new();
    };
    if date.contains('/') && time.contains(':') {
        time.to_owned()
    } else {
        String::new()
    }
}

fn parse_whisper(timestamp: String, direction: TradeDirection, rest: &str) -> Option<TradeWhisper> {
    let (sender_raw, raw_message) = rest.split_once(": ")?;
    let player = strip_guild_tag(sender_raw);
    if player.is_empty() {
        return None;
    }

    let (item_name, price, league, stash_tab, stash_pos) = parse_trade_payload(raw_message)?;

    Some(TradeWhisper {
        timestamp,
        direction,
        player,
        item_name,
        price,
        league,
        stash_tab,
        stash_pos,
        raw_message: raw_message.to_owned(),
    })
}

fn strip_guild_tag(sender: &str) -> String {
    let trimmed = sender.trim();
    if trimmed.starts_with('<')
        && let Some((_, name)) = trimmed.split_once("> ")
    {
        return name.trim().to_owned();
    }
    trimmed.to_owned()
}

type TradePayloadParts = (String, String, String, Option<String>, Option<(u32, u32)>);

fn parse_trade_payload(msg: &str) -> Option<TradePayloadParts> {
    let (is_ru, after_prefix) = if let Some(rest) = msg
        .strip_prefix("Hi, I would like to buy your ")
        .or_else(|| msg.strip_prefix("Hi, I'd like to buy your "))
    {
        (false, rest)
    } else {
        let rest = msg
            .strip_prefix("Здравствуйте, хочу купить у вас ")
            .or_else(|| msg.strip_prefix("Здравствуйте, я хотел бы купить у вас "))?;
        (true, rest)
    };

    let (stash_tab, stash_pos, core) = extract_stash_metadata(after_prefix);

    let (item_and_price, league) = if is_ru {
        if let Some((left, lg)) = core.rsplit_once(" в лиге ") {
            (left.trim(), lg.trim())
        } else {
            (core.trim(), "")
        }
    } else if let Some((left, lg)) = core.rsplit_once(" in ") {
        (left.trim(), lg.trim())
    } else {
        (core.trim(), "")
    };

    let (item_name, price) = split_item_and_price(item_and_price, is_ru);
    if item_name.is_empty() {
        return None;
    }

    Some((item_name, price, league.to_owned(), stash_tab, stash_pos))
}

fn extract_stash_metadata(text: &str) -> (Option<String>, Option<(u32, u32)>, &str) {
    let marker = text
        .rfind(" (stash tab \"")
        .or_else(|| text.rfind(" (секция \""));
    let Some(idx) = marker else {
        return (None, None, text);
    };

    let meta = &text[idx + 2..];
    let core = text[..idx].trim();

    let tab = meta
        .split_once('"')
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(t, _)| t.to_owned());

    let pos = extract_stash_coords(meta);
    (tab, pos, core)
}

fn extract_stash_coords(meta: &str) -> Option<(u32, u32)> {
    let after_pos = meta
        .split_once("position:")
        .or_else(|| meta.split_once("позиция:"))
        .map(|(_, r)| r)?;

    let mut nums = after_pos
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<u32>().ok());
    let x = nums.next()?;
    let y = nums.next()?;
    Some((x, y))
}

fn split_item_and_price(item_and_price: &str, is_ru: bool) -> (String, String) {
    let markers: &[&str] = if is_ru {
        &[" за ", " в обмен на "]
    } else {
        &[" listed for ", " for my "]
    };

    for &marker in markers {
        if let Some((item, price)) = item_and_price.rsplit_once(marker) {
            return (item.trim().to_owned(), price.trim().to_owned());
        }
    }

    // Cross-locale fallback in case one fragment uses mixed template
    for &marker in &[" listed for ", " for my ", " за "] {
        if let Some((item, price)) = item_and_price.rsplit_once(marker) {
            return (item.trim().to_owned(), price.trim().to_owned());
        }
    }

    (item_and_price.trim().to_owned(), String::new())
}

fn parse_system_event(sys: &str) -> Option<LogEvent> {
    if let Some(player) = sys
        .strip_suffix(" has joined the area.")
        .or_else(|| sys.strip_suffix(" присоединился к области."))
        .or_else(|| sys.strip_suffix(" присоединилась к области."))
    {
        return Some(LogEvent::PlayerJoinedArea {
            player: player.trim().to_owned(),
        });
    }

    if let Some(player) = sys
        .strip_suffix(" has left the area.")
        .or_else(|| sys.strip_suffix(" покинул область."))
        .or_else(|| sys.strip_suffix(" покинула область."))
    {
        return Some(LogEvent::PlayerLeftArea {
            player: player.trim().to_owned(),
        });
    }

    if let Some(area) = sys
        .strip_prefix("You have entered ")
        .or_else(|| sys.strip_prefix("Вы вошли в область "))
        .or_else(|| sys.strip_prefix("Вы вошли в "))
    {
        return Some(LogEvent::ZoneChanged {
            area: area.trim_end_matches('.').trim().to_owned(),
        });
    }

    if sys.starts_with("AFK mode is now ON") || sys.starts_with("Режим АФК включ") {
        return Some(LogEvent::AfkStatusChanged { afk: true });
    }
    if sys.starts_with("AFK mode is now OFF") || sys.starts_with("Режим АФК выключ") {
        return Some(LogEvent::AfkStatusChanged { afk: false });
    }

    None
}
