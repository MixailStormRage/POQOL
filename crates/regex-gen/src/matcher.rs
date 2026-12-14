//! Block-based in-game PoE 2 regex simulator (`match_poe2_regex_item`, `parse_quoted_groups`,
//! `has_unsupported_optional`) ported faithfully on Unicode `char` slices.

/// Item search block representation matching Path of Exile 2's in-game stash/vendor indexing.
///
/// Each entry in `implicits`, `mods`, `properties`, `additional`, plus `name`, `type_name`, and
/// `rarity` is searched independently (`.*` does not cross block boundaries, while space-separated
/// quoted groups search across all blocks and `!X` excludes items matching `X` anywhere).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct GameItemText<'a> {
    pub name: Option<&'a str>,
    pub type_name: Option<&'a str>,
    pub properties: &'a [&'a str],
    pub mods: &'a [&'a str],
    pub implicits: &'a [&'a str],
    pub rarity: Option<&'a str>,
    pub additional: &'a [&'a str],
    pub description: &'a [&'a str],
}

impl<'a> GameItemText<'a> {
    /// Returns all indexed searchable text blocks (deliberately omitting `description`).
    #[must_use]
    pub fn search_blocks(&self) -> Vec<&'a str> {
        let mut blocks = Vec::new();
        if let Some(n) = self.name {
            blocks.push(n);
        }
        if let Some(t) = self.type_name {
            blocks.push(t);
        }
        if let Some(r) = self.rarity {
            blocks.push(r);
        }
        blocks.extend_from_slice(self.properties);
        blocks.extend_from_slice(self.implicits);
        blocks.extend_from_slice(self.mods);
        blocks.extend_from_slice(self.additional);
        blocks
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CharRange {
    from: u32,
    to: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Literal(Vec<char>),
    Dot,
    DotStar,
    Pipe,
    Bang,
    CharClass {
        ranges: Vec<CharRange>,
        negated: bool,
    },
    GroupOpen,
    GroupClose,
    LookaheadNegOpen,
    LookaheadClose,
    Optional,
    QuantifierMin(usize),
    AnchorStart,
    AnchorEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParenCtx {
    Group,
    LookaheadNeg,
}

fn tokenize(pattern: &str) -> Vec<Token> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut tokens = Vec::new();
    let mut paren_stack = Vec::new();
    let mut i = 0usize;

    while i < chars.len() {
        let ch = chars[i];

        if ch == '(' && i + 2 < chars.len() && chars[i + 1] == '?' && chars[i + 2] == '!' {
            tokens.push(Token::LookaheadNegOpen);
            paren_stack.push(ParenCtx::LookaheadNeg);
            i += 3;
            continue;
        }

        if ch == '.' && i + 1 < chars.len() && chars[i + 1] == '*' {
            tokens.push(Token::DotStar);
            i += 2;
        } else if ch == '.' {
            tokens.push(Token::Dot);
            i += 1;
        } else if ch == '|' {
            tokens.push(Token::Pipe);
            i += 1;
        } else if ch == '!' {
            tokens.push(Token::Bang);
            i += 1;
        } else if ch == '(' {
            tokens.push(Token::GroupOpen);
            paren_stack.push(ParenCtx::Group);
            i += 1;
        } else if ch == ')' {
            match paren_stack.pop() {
                Some(ParenCtx::LookaheadNeg) => tokens.push(Token::LookaheadClose),
                _ => tokens.push(Token::GroupClose),
            }
            i += 1;
        } else if ch == '?' {
            tokens.push(Token::Optional);
            i += 1;
        } else if ch == '^' {
            tokens.push(Token::AnchorStart);
            i += 1;
        } else if ch == '$' {
            tokens.push(Token::AnchorEnd);
            i += 1;
        } else if ch == '[' {
            i += 1;
            let mut ranges = Vec::new();
            let mut negated = false;
            if i < chars.len() && chars[i] == '^' {
                negated = true;
                i += 1;
            }
            while i < chars.len() && chars[i] != ']' {
                let from = lower_char(chars[i]) as u32;
                if i + 2 < chars.len() && chars[i + 1] == '-' && chars[i + 2] != ']' {
                    let to = lower_char(chars[i + 2]) as u32;
                    ranges.push(CharRange { from, to });
                    i += 3;
                } else {
                    ranges.push(CharRange { from, to: from });
                    i += 1;
                }
            }
            if i < chars.len() {
                i += 1;
            }
            tokens.push(Token::CharClass { ranges, negated });
        } else if ch == '{' {
            i += 1;
            let mut num_str = String::new();
            while i < chars.len() && chars[i].is_ascii_digit() {
                num_str.push(chars[i]);
                i += 1;
            }
            if i < chars.len() && chars[i] == ',' {
                i += 1;
            }
            if i < chars.len() && chars[i] == '}' {
                i += 1;
            }
            if let Ok(min) = num_str.parse::<usize>()
                && min > 0
            {
                tokens.push(Token::QuantifierMin(min));
            }
        } else if ch == '\\' {
            i += 1;
            if i < chars.len() {
                let esc = chars[i];
                if esc == 'd' {
                    tokens.push(Token::CharClass {
                        ranges: vec![CharRange { from: 48, to: 57 }],
                        negated: false,
                    });
                } else {
                    tokens.push(Token::Literal(vec![lower_char(esc)]));
                }
                i += 1;
            }
        } else {
            let mut lit = Vec::new();
            while i < chars.len() {
                let c = chars[i];
                if matches!(
                    c,
                    '.' | '|' | '!' | '(' | ')' | '[' | '^' | '$' | '\\' | '?' | '{'
                ) {
                    break;
                }
                lit.push(lower_char(c));
                i += 1;
            }
            if !lit.is_empty() {
                tokens.push(Token::Literal(lit));
            }
        }
    }

    tokens
}

/// Returns `true` if `pattern` uses a bare `?` quantifier outside `(?!...)` lookaheads
/// (which Path of Exile 2 does not support).
#[must_use]
pub fn has_unsupported_optional(pattern: &str) -> bool {
    tokenize(pattern)
        .into_iter()
        .any(|t| matches!(t, Token::Optional))
}

#[derive(Debug, Clone)]
enum PoE2Regex {
    Alternation(Vec<PoE2Regex>),
    Sequence(Vec<PoE2Regex>),
    Negation(Box<PoE2Regex>),
    Literal(Vec<char>),
    Dot,
    DotStar,
    CharClass {
        ranges: Vec<CharRange>,
        negated: bool,
    },
    Optional(Box<PoE2Regex>),
    RepeatMin {
        inner: Box<PoE2Regex>,
        min: usize,
    },
    AnchorStart,
    AnchorEnd,
    LookaheadNeg(Box<PoE2Regex>),
}

fn parse_poe2_regex(pattern: &str) -> PoE2Regex {
    let tokens = tokenize(pattern);
    let mut pos = 0usize;

    fn parse_alternation(tokens: &[Token], pos: &mut usize) -> PoE2Regex {
        let mut alts = vec![parse_sequence(tokens, pos)];
        while *pos < tokens.len() && tokens[*pos] == Token::Pipe {
            *pos += 1;
            alts.push(parse_sequence(tokens, pos));
        }
        if alts.len() == 1 {
            alts.pop().unwrap()
        } else {
            PoE2Regex::Alternation(alts)
        }
    }

    fn parse_sequence(tokens: &[Token], pos: &mut usize) -> PoE2Regex {
        let mut items: Vec<PoE2Regex> = Vec::new();
        while *pos < tokens.len() {
            match &tokens[*pos] {
                Token::Pipe | Token::GroupClose | Token::LookaheadClose => break,
                Token::Optional => {
                    *pos += 1;
                    if let Some(last) = items.pop() {
                        items.push(PoE2Regex::Optional(Box::new(last)));
                    }
                }
                Token::QuantifierMin(min) => {
                    let min_val = *min;
                    *pos += 1;
                    if let Some(last) = items.pop() {
                        items.push(PoE2Regex::RepeatMin {
                            inner: Box::new(last),
                            min: min_val,
                        });
                    }
                }
                Token::LookaheadNegOpen => {
                    *pos += 1;
                    let inner = parse_alternation(tokens, pos);
                    if *pos < tokens.len() && tokens[*pos] == Token::LookaheadClose {
                        *pos += 1;
                    }
                    items.push(PoE2Regex::LookaheadNeg(Box::new(inner)));
                }
                Token::Bang => {
                    *pos += 1;
                    let inner = parse_alternation(tokens, pos);
                    items.push(PoE2Regex::Negation(Box::new(inner)));
                }
                Token::GroupOpen => {
                    *pos += 1;
                    let inner = parse_alternation(tokens, pos);
                    if *pos < tokens.len() && tokens[*pos] == Token::GroupClose {
                        *pos += 1;
                    }
                    items.push(inner);
                }
                Token::Literal(chars) => {
                    items.push(PoE2Regex::Literal(chars.clone()));
                    *pos += 1;
                }
                Token::Dot => {
                    items.push(PoE2Regex::Dot);
                    *pos += 1;
                }
                Token::DotStar => {
                    items.push(PoE2Regex::DotStar);
                    *pos += 1;
                }
                Token::CharClass { ranges, negated } => {
                    items.push(PoE2Regex::CharClass {
                        ranges: ranges.clone(),
                        negated: *negated,
                    });
                    *pos += 1;
                }
                Token::AnchorStart => {
                    items.push(PoE2Regex::AnchorStart);
                    *pos += 1;
                }
                Token::AnchorEnd => {
                    items.push(PoE2Regex::AnchorEnd);
                    *pos += 1;
                }
            }
        }
        if items.len() == 1 {
            items.pop().unwrap()
        } else {
            PoE2Regex::Sequence(items)
        }
    }

    parse_alternation(&tokens, &mut pos)
}

fn match_at(regex: &PoE2Regex, text: &[char], start: usize) -> Option<usize> {
    match regex {
        PoE2Regex::Literal(pat) => {
            if start + pat.len() <= text.len() && &text[start..start + pat.len()] == pat.as_slice()
            {
                Some(start + pat.len())
            } else {
                None
            }
        }
        PoE2Regex::Dot => (start < text.len()).then_some(start + 1),
        PoE2Regex::DotStar => Some(text.len()),
        PoE2Regex::CharClass { ranges, negated } => {
            if start >= text.len() {
                return None;
            }
            let code = text[start] as u32;
            let in_range = ranges.iter().any(|r| code >= r.from && code <= r.to);
            let ok = if *negated { !in_range } else { in_range };
            ok.then_some(start + 1)
        }
        PoE2Regex::Optional(inner) => match_at(inner, text, start).or(Some(start)),
        PoE2Regex::RepeatMin { inner, min } => {
            let mut end = start;
            for _ in 0..*min {
                end = match_at(inner, text, end)?;
            }
            while let Some(next_end) = match_at(inner, text, end) {
                if next_end > end {
                    end = next_end;
                } else {
                    break;
                }
            }
            Some(end)
        }
        PoE2Regex::Sequence(items) => match_sequence_at(items, text, start),
        PoE2Regex::Alternation(alts) => {
            for alt in alts {
                if let Some(end) = match_at(alt, text, start) {
                    return Some(end);
                }
            }
            None
        }
        PoE2Regex::Negation(inner) => {
            if (0..=text.len()).any(|i| match_at(inner, text, i).is_some()) {
                None
            } else {
                Some(start)
            }
        }
        PoE2Regex::LookaheadNeg(inner) => {
            if match_at(inner, text, start).is_some() {
                None
            } else {
                Some(start)
            }
        }
        PoE2Regex::AnchorStart => (start == 0).then_some(start),
        PoE2Regex::AnchorEnd => (start == text.len()).then_some(start),
    }
}

fn match_sequence_at(items: &[PoE2Regex], text: &[char], pos: usize) -> Option<usize> {
    let Some((first, rest)) = items.split_first() else {
        return Some(pos);
    };

    match first {
        PoE2Regex::DotStar => {
            if rest.is_empty() {
                return Some(text.len());
            }
            for try_pos in (pos..=text.len()).rev() {
                if let Some(end) = match_sequence_at(rest, text, try_pos) {
                    return Some(end);
                }
            }
            None
        }
        PoE2Regex::AnchorStart => {
            if pos == 0 {
                match_sequence_at(rest, text, pos)
            } else {
                None
            }
        }
        PoE2Regex::AnchorEnd => {
            if pos == text.len() {
                match_sequence_at(rest, text, pos)
            } else {
                None
            }
        }
        PoE2Regex::Optional(inner) => {
            if let Some(next_pos) = match_at(inner, text, pos)
                && let Some(end) = match_sequence_at(rest, text, next_pos)
            {
                return Some(end);
            }
            match_sequence_at(rest, text, pos)
        }
        _ => {
            let next_pos = match_at(first, text, pos)?;
            match_sequence_at(rest, text, next_pos)
        }
    }
}

/// Splits a compiled PoE 2 regex string into its top-level space-separated quoted groups.
#[must_use]
pub fn parse_quoted_groups(regex_str: &str) -> Vec<String> {
    if regex_str.is_empty() {
        return Vec::new();
    }

    let mut groups = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;

    for ch in regex_str.chars() {
        if ch == '"' {
            if in_quotes {
                groups.push(std::mem::take(&mut current));
                in_quotes = false;
            } else {
                in_quotes = true;
            }
        } else if ch == ' ' && !in_quotes {
            if !current.is_empty() {
                groups.push(std::mem::take(&mut current));
            }
        } else {
            current.push(ch);
        }
    }

    if !current.is_empty() {
        groups.push(current);
    }
    groups
}

/// Matches a single quoted PoE 2 regex group against `text` (substring search across positions).
#[must_use]
pub fn match_quoted_group(pattern: &str, text: &str) -> bool {
    let ast = parse_poe2_regex(pattern);
    let text_chars: Vec<char> = text.chars().map(lower_char).collect();
    (0..=text_chars.len()).any(|i| match_at(&ast, &text_chars, i).is_some())
}

/// Matches a full PoE 2 regex string against a single flat string (every quoted group must match).
#[must_use]
pub fn match_poe2_regex(regex_str: &str, text: &str) -> bool {
    if regex_str.is_empty() || text.is_empty() {
        return false;
    }
    let groups = parse_quoted_groups(regex_str);
    !groups.is_empty() && groups.iter().all(|g| match_quoted_group(g, text))
}

/// Simulates PoE 2's block-based stash/vendor/map search against a [`GameItemText`].
#[must_use]
pub fn match_poe2_regex_item(regex_str: &str, item: &GameItemText<'_>) -> bool {
    if regex_str.is_empty() {
        return false;
    }
    let blocks = item.search_blocks();
    if blocks.is_empty() {
        return false;
    }
    let groups = parse_quoted_groups(regex_str);
    if groups.is_empty() {
        return false;
    }

    for group in groups {
        if let Some(inner) = group.strip_prefix('!') {
            if blocks.iter().any(|b| match_quoted_group(inner, b)) {
                return false;
            }
        } else if !blocks.iter().any(|b| match_quoted_group(&group, b)) {
            return false;
        }
    }

    true
}

#[inline]
fn lower_char(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}
