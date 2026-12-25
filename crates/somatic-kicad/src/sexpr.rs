use thiserror::Error;

#[derive(Debug, Error)]
pub enum SExprError {
    #[error("Unexpected end of input while parsing S-expression")]
    UnexpectedEof,
    #[error("Unexpected closing parenthesis at byte {0}")]
    UnexpectedClose(usize),
    #[error("Unterminated string literal at byte {0}")]
    UnterminatedString(usize),
    #[error("Empty S-expression input")]
    Empty,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SExpr {
    Atom(String),
    Str(String),
    List(Vec<SExpr>),
}

impl SExpr {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Atom(s) | Self::Str(s) => Some(s.as_str()),
            Self::List(_) => None,
        }
    }

    pub fn as_f32(&self) -> Option<f32> {
        self.as_str()?.parse::<f32>().ok()
    }

    pub fn as_i32(&self) -> Option<i32> {
        self.as_str()?.parse::<i32>().ok()
    }

    pub fn as_list(&self) -> Option<&[SExpr]> {
        match self {
            Self::List(items) => Some(items.as_slice()),
            _ => None,
        }
    }

    /// Return the leading atom tag if this node is a non-empty list.
    pub fn tag(&self) -> Option<&str> {
        self.as_list()?.first()?.as_str()
    }

    pub fn arg(&self, index: usize) -> Option<&SExpr> {
        self.as_list()?.get(index)
    }

    pub fn str_arg(&self, index: usize) -> Option<&str> {
        self.arg(index)?.as_str()
    }

    pub fn f32_arg(&self, index: usize) -> Option<f32> {
        self.arg(index)?.as_f32()
    }

    pub fn find_child(&self, tag: &str) -> Option<&SExpr> {
        self.as_list()?
            .iter()
            .skip(1)
            .find(|item| item.tag() == Some(tag))
    }

    pub fn find_children<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = &'a SExpr> + 'a {
        self.as_list()
            .into_iter()
            .flatten()
            .skip(1)
            .filter(move |item| item.tag() == Some(tag))
    }
}

pub fn parse_sexpr(input: &str) -> Result<SExpr, SExprError> {
    let bytes = input.as_bytes();
    let mut pos = 0usize;
    skip_ws(bytes, &mut pos);
    if pos >= bytes.len() {
        return Err(SExprError::Empty);
    }
    parse_node(bytes, &mut pos)
}

fn skip_ws(bytes: &[u8], pos: &mut usize) {
    while *pos < bytes.len() {
        let b = bytes[*pos];
        if b.is_ascii_whitespace() {
            *pos += 1;
        } else if b == b';' {
            while *pos < bytes.len() && bytes[*pos] != b'\n' {
                *pos += 1;
            }
        } else {
            break;
        }
    }
}

fn parse_node(bytes: &[u8], pos: &mut usize) -> Result<SExpr, SExprError> {
    skip_ws(bytes, pos);
    if *pos >= bytes.len() {
        return Err(SExprError::UnexpectedEof);
    }
    match bytes[*pos] {
        b'(' => {
            *pos += 1;
            let mut items = Vec::new();
            loop {
                skip_ws(bytes, pos);
                if *pos >= bytes.len() {
                    return Err(SExprError::UnexpectedEof);
                }
                if bytes[*pos] == b')' {
                    *pos += 1;
                    return Ok(SExpr::List(items));
                }
                items.push(parse_node(bytes, pos)?);
            }
        }
        b')' => Err(SExprError::UnexpectedClose(*pos)),
        b'"' => parse_quoted(bytes, pos),
        _ => parse_atom(bytes, pos),
    }
}

fn parse_quoted(bytes: &[u8], pos: &mut usize) -> Result<SExpr, SExprError> {
    let start = *pos;
    *pos += 1; // skip opening '"'
    let mut out = String::new();
    while *pos < bytes.len() {
        let b = bytes[*pos];
        if b == b'\\' {
            *pos += 1;
            if *pos >= bytes.len() {
                return Err(SExprError::UnterminatedString(start));
            }
            let esc = bytes[*pos];
            match esc {
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                other => out.push(other as char),
            }
            *pos += 1;
        } else if b == b'"' {
            *pos += 1;
            return Ok(SExpr::Str(out));
        } else {
            // Preserve UTF-8 cleanly
            let rest = std::str::from_utf8(&bytes[*pos..]).unwrap_or_default();
            if let Some(ch) = rest.chars().next() {
                out.push(ch);
                *pos += ch.len_utf8();
            } else {
                *pos += 1;
            }
        }
    }
    Err(SExprError::UnterminatedString(start))
}

fn parse_atom(bytes: &[u8], pos: &mut usize) -> Result<SExpr, SExprError> {
    let start = *pos;
    while *pos < bytes.len() {
        let b = bytes[*pos];
        if b.is_ascii_whitespace() || b == b'(' || b == b')' || b == b'"' {
            break;
        }
        *pos += 1;
    }
    let s = String::from_utf8_lossy(&bytes[start..*pos]).into_owned();
    Ok(SExpr::Atom(s))
}
