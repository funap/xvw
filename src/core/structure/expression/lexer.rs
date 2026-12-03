#[derive(Debug, Clone, PartialEq)]
pub(super) enum Token {
    Number(i64),
    UnsignedNumber(u64),
    Float(f64),
    Identifier(String),
    String(String),
    FString(Vec<(bool, String)>),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Equal,
    NotEqual,
    GreaterEqual,
    LessEqual,
    Greater,
    Less,
    And,
    Or,
    Amp,
    Pipe,
    Bang,
    Shl,
    Shr,
    Caret,
    Tilde,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Dot,
    Comma,
    Question,
    Colon,
    ColonColon,
    #[allow(clippy::upper_case_acronyms)]
    EOF,
}

pub(super) struct Lexer<'a> {
    pub(super) input: &'a str,
    pub(super) pos: usize,
}

impl<'a> Lexer<'a> {
    pub(super) fn new(input: &'a str) -> Self {
        Self { input, pos: 0 }
    }

    pub(super) fn next_token(&mut self) -> Token {
        self.skip_whitespace();
        if self.pos >= self.input.len() {
            return Token::EOF;
        }

        let ch = self.current_char();
        if ch.is_ascii_digit() {
            return self.lex_number();
        }
        if ch == 'f' && self.pos + 1 < self.input.len() && self.input[self.pos + 1..].starts_with('"') {
            return self.lex_fstring();
        }
        if ch.is_alphabetic() || ch == '_' {
            return self.lex_identifier();
        }
        if ch == '\'' || ch == '"' {
            return self.lex_string();
        }

        self.pos += ch.len_utf8();
        match ch {
            '+' => Token::Plus,
            '-' => Token::Minus,
            '*' => Token::Star,
            '/' => Token::Slash,
            '%' => Token::Percent,
            '(' => Token::LParen,
            ')' => Token::RParen,
            '[' => Token::LBracket,
            ']' => Token::RBracket,
            '.' => Token::Dot,
            ',' => Token::Comma,
            '?' => Token::Question,
            '^' => Token::Caret,
            '~' => Token::Tilde,
            ':' => {
                if self.pos < self.input.len() && self.current_char() == ':' {
                    self.pos += 1;
                    Token::ColonColon
                } else {
                    Token::Colon
                }
            }
            '!' => {
                if self.pos < self.input.len() && self.current_char() == '=' {
                    self.pos += 1;
                    Token::NotEqual
                } else {
                    Token::Bang
                }
            }
            '=' => {
                if self.pos < self.input.len() && self.current_char() == '=' {
                    self.pos += 1;
                }
                Token::Equal
            }
            '>' => {
                if self.pos < self.input.len() && self.current_char() == '=' {
                    self.pos += 1;
                    Token::GreaterEqual
                } else if self.pos < self.input.len() && self.current_char() == '>' {
                    self.pos += 1;
                    Token::Shr
                } else {
                    Token::Greater
                }
            }
            '<' => {
                if self.pos < self.input.len() && self.current_char() == '=' {
                    self.pos += 1;
                    Token::LessEqual
                } else if self.pos < self.input.len() && self.current_char() == '<' {
                    self.pos += 1;
                    Token::Shl
                } else {
                    Token::Less
                }
            }
            '&' => {
                if self.pos < self.input.len() && self.current_char() == '&' {
                    self.pos += 1;
                    Token::And
                } else {
                    Token::Amp
                }
            }
            '|' => {
                if self.pos < self.input.len() && self.current_char() == '|' {
                    self.pos += 1;
                    Token::Or
                } else {
                    Token::Pipe
                }
            }
            _ => Token::EOF,
        }
    }

    fn current_char(&self) -> char {
        self.input[self.pos..].chars().next().unwrap_or('\0')
    }

    fn skip_whitespace(&mut self) {
        loop {
            while self.pos < self.input.len() && self.current_char().is_whitespace() {
                self.pos += self.current_char().len_utf8();
            }
            if self.pos < self.input.len() && self.current_char() == '#' {
                while self.pos < self.input.len() && self.current_char() != '\n' {
                    self.pos += self.current_char().len_utf8();
                }
            } else {
                break;
            }
        }
    }

    fn u64_to_token(val: u64) -> Token {
        if let Ok(i) = i64::try_from(val) {
            Token::Number(i)
        } else {
            Token::UnsignedNumber(val)
        }
    }

    fn lex_number(&mut self) -> Token {
        let start = self.pos;
        if self.current_char() == '0' {
            self.pos += 1;
            if self.pos < self.input.len() {
                let next = self.current_char();
                if next == 'x' || next == 'X' {
                    self.pos += 1;
                    let hex_start = self.pos;
                    while self.pos < self.input.len() && (self.current_char().is_ascii_hexdigit() || self.current_char() == '_') {
                        self.pos += 1;
                    }
                    let hex_str: String = self.input[hex_start..self.pos].chars().filter(|c| *c != '_').collect();
                    let val = u64::from_str_radix(&hex_str, 16).unwrap_or(0);
                    return Self::u64_to_token(val);
                }
                if next == 'b' || next == 'B' {
                    self.pos += 1;
                    let bin_start = self.pos;
                    while self.pos < self.input.len() && (self.current_char() == '0' || self.current_char() == '1' || self.current_char() == '_') {
                        self.pos += 1;
                    }
                    let bin_str: String = self.input[bin_start..self.pos].chars().filter(|c| *c != '_').collect();
                    let val = u64::from_str_radix(&bin_str, 2).unwrap_or(0);
                    return Self::u64_to_token(val);
                }
                if next == 'o' || next == 'O' {
                    self.pos += 1;
                    let oct_start = self.pos;
                    while self.pos < self.input.len() && (matches!(self.current_char(), '0'..='7') || self.current_char() == '_') {
                        self.pos += 1;
                    }
                    let oct_str: String = self.input[oct_start..self.pos].chars().filter(|c| *c != '_').collect();
                    let val = u64::from_str_radix(&oct_str, 8).unwrap_or(0);
                    return Self::u64_to_token(val);
                }
            }
        }
        while self.pos < self.input.len() && (self.current_char().is_ascii_digit() || self.current_char() == '_') {
            self.pos += 1;
        }
        let mut is_float = false;
        // Check for fractional part
        if self.pos < self.input.len() && self.current_char() == '.' {
            let next_pos = self.pos + 1;
            if next_pos < self.input.len() && self.input[next_pos..].chars().next().is_some_and(|c| c.is_ascii_digit()) {
                is_float = true;
                self.pos += 1; // consume '.'
                while self.pos < self.input.len() && (self.current_char().is_ascii_digit() || self.current_char() == '_') {
                    self.pos += 1;
                }
            }
        }
        // Check for scientific notation exponent (e.g. 1.5e3, 2e-4)
        if self.pos < self.input.len() && (self.current_char() == 'e' || self.current_char() == 'E') {
            let mut exp_pos = self.pos + 1;
            if exp_pos < self.input.len() {
                let sign_ch = self.input[exp_pos..].chars().next().unwrap_or('\0');
                if sign_ch == '+' || sign_ch == '-' {
                    exp_pos += 1;
                }
                if exp_pos < self.input.len() && self.input[exp_pos..].chars().next().is_some_and(|c| c.is_ascii_digit()) {
                    is_float = true;
                    self.pos = exp_pos;
                    while self.pos < self.input.len() && (self.current_char().is_ascii_digit() || self.current_char() == '_') {
                        self.pos += 1;
                    }
                }
            }
        }
        let clean_str: String = self.input[start..self.pos].chars().filter(|c| *c != '_').collect();
        if is_float {
            let val: f64 = clean_str.parse().unwrap_or(0.0);
            return Token::Float(val);
        }
        if let Ok(i) = clean_str.parse::<i64>() {
            Token::Number(i)
        } else if let Ok(u) = clean_str.parse::<u64>() {
            Token::UnsignedNumber(u)
        } else {
            Token::Number(0)
        }
    }

    fn lex_identifier(&mut self) -> Token {
        let start = self.pos;
        while self.pos < self.input.len() && (self.current_char().is_alphanumeric() || self.current_char() == '_') {
            self.pos += self.current_char().len_utf8();
        }
        Token::Identifier(self.input[start..self.pos].to_string())
    }

    fn decode_escape(&mut self) -> Option<char> {
        if self.pos >= self.input.len() {
            return None;
        }
        let esc = self.current_char();
        self.pos += esc.len_utf8();
        match esc {
            'n' => Some('\n'),
            'r' => Some('\r'),
            't' => Some('\t'),
            '\\' => Some('\\'),
            '"' => Some('"'),
            '\'' => Some('\''),
            'a' => Some('\x07'),
            'b' => Some('\x08'),
            'v' => Some('\x0b'),
            'f' => Some('\x0c'),
            'e' => Some('\x1b'),
            'x' => {
                let hex_start = self.pos;
                let mut count = 0;
                while count < 2 && self.pos < self.input.len() && self.current_char().is_ascii_hexdigit() {
                    self.pos += 1;
                    count += 1;
                }
                u32::from_str_radix(&self.input[hex_start..self.pos], 16).ok().and_then(char::from_u32)
            }
            'u' => {
                let hex_start = self.pos;
                let mut count = 0;
                while count < 4 && self.pos < self.input.len() && self.current_char().is_ascii_hexdigit() {
                    self.pos += 1;
                    count += 1;
                }
                u32::from_str_radix(&self.input[hex_start..self.pos], 16).ok().and_then(char::from_u32)
            }
            '0'..='7' => {
                let mut oct_str = String::from(esc);
                let mut count = 1;
                while count < 3 && self.pos < self.input.len() && matches!(self.current_char(), '0'..='7') {
                    oct_str.push(self.current_char());
                    self.pos += 1;
                    count += 1;
                }
                u32::from_str_radix(&oct_str, 8).ok().and_then(char::from_u32)
            }
            other => Some(other),
        }
    }

    fn lex_string(&mut self) -> Token {
        let quote = self.current_char();
        self.pos += quote.len_utf8();
        if quote == '\'' {
            let start = self.pos;
            while self.pos < self.input.len() && self.current_char() != quote {
                self.pos += self.current_char().len_utf8();
            }
            let s = self.input[start..self.pos].to_string();
            if self.pos < self.input.len() {
                self.pos += quote.len_utf8();
            }
            return Token::String(s);
        }

        let mut s = String::new();
        while self.pos < self.input.len() {
            let ch = self.current_char();
            if ch == quote {
                self.pos += ch.len_utf8();
                break;
            }
            if ch == '\\' {
                self.pos += 1;
                if let Some(decoded) = self.decode_escape() {
                    s.push(decoded);
                }
            } else {
                s.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Token::String(s)
    }

    fn lex_fstring(&mut self) -> Token {
        self.pos += 2; // skip `f"`
        let mut parts: Vec<(bool, String)> = Vec::new();
        let mut lit = String::new();
        while self.pos < self.input.len() {
            let ch = self.current_char();
            if ch == '"' {
                self.pos += 1;
                break;
            }
            if ch == '{' {
                self.pos += 1;
                if self.pos < self.input.len() && self.current_char() == '{' {
                    self.pos += 1;
                    lit.push('{');
                    continue;
                }
                if !lit.is_empty() {
                    parts.push((false, std::mem::take(&mut lit)));
                }
                let expr_start = self.pos;
                let mut depth = 1usize;
                let mut inner_quote: Option<char> = None;
                let mut escaped = false;
                while self.pos < self.input.len() && depth > 0 {
                    let c = self.current_char();
                    self.pos += c.len_utf8();
                    if let Some(q) = inner_quote {
                        if escaped {
                            escaped = false;
                        } else if c == '\\' && q == '"' {
                            escaped = true;
                        } else if c == q {
                            inner_quote = None;
                        }
                    } else if c == '\'' || c == '"' {
                        inner_quote = Some(c);
                    } else if c == '{' {
                        depth += 1;
                    } else if c == '}' {
                        depth -= 1;
                        if depth == 0 {
                            let expr_end = self.pos - 1;
                            parts.push((true, self.input[expr_start..expr_end].to_string()));
                            break;
                        }
                    }
                }
            } else if ch == '}' {
                self.pos += 1;
                if self.pos < self.input.len() && self.current_char() == '}' {
                    self.pos += 1;
                }
                lit.push('}');
            } else if ch == '\\' {
                self.pos += 1;
                if let Some(decoded) = self.decode_escape() {
                    lit.push(decoded);
                }
            } else {
                lit.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        if !lit.is_empty() {
            parts.push((false, lit));
        }
        Token::FString(parts)
    }
}
