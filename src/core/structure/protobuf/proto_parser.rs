use std::fmt;

/// Syntax version declared in a `.proto` file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProtoSyntax {
    #[default]
    Proto2,
    Proto3,
    Edition,
}

/// Field presence / cardinality label in a `.proto` AST.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtoFieldLabel {
    Optional,
    Required,
    Repeated,
}

/// Raw field type parsed from `.proto` syntax before schema name resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtoAstFieldType {
    Named(String),
    Map { key: String, value: String },
}

/// A parsed field declaration inside a message, oneof, or extend block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtoAstField {
    pub label: Option<ProtoFieldLabel>,
    pub field_type: ProtoAstFieldType,
    pub name: String,
    pub number: u32,
    pub packed: Option<bool>,
}

/// A parsed `oneof` block inside a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtoAstOneof {
    pub name: String,
    pub fields: Vec<ProtoAstField>,
}

/// A parsed proto2 `group` field and its inline message body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtoAstGroup {
    pub label: Option<ProtoFieldLabel>,
    pub name: String,
    pub number: u32,
    pub message: ProtoAstMessage,
}

/// A parsed `extend` block adding fields to an existing message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtoAstExtend {
    pub target: String,
    pub fields: Vec<ProtoAstField>,
    pub groups: Vec<ProtoAstGroup>,
}

/// A parsed `message` block with nested definitions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtoAstMessage {
    pub name: String,
    pub fields: Vec<ProtoAstField>,
    pub oneofs: Vec<ProtoAstOneof>,
    pub nested_messages: Vec<ProtoAstMessage>,
    pub nested_enums: Vec<ProtoAstEnum>,
    pub extends: Vec<ProtoAstExtend>,
    pub groups: Vec<ProtoAstGroup>,
}

/// A parsed `enum` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtoAstEnum {
    pub name: String,
    pub allow_alias: bool,
    pub values: Vec<(String, i32)>,
}

/// Top-level item inside a `.proto` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtoItem {
    Message(ProtoAstMessage),
    Enum(ProtoAstEnum),
    Extend(ProtoAstExtend),
}

/// Parsed representation of a single `.proto` source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedProtoFile {
    pub syntax: ProtoSyntax,
    pub package: Option<String>,
    pub imports: Vec<String>,
    pub items: Vec<ProtoItem>,
}

/// Structured error code produced while lexing or parsing a `.proto` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtoParseErrorKind {
    UnterminatedBlockComment,
    UnterminatedStringLiteral,
    UnterminatedEscape,
    UnexpectedChar(char),
    ExpectedSymbol(char),
    ExpectedIdentifier,
    ExpectedStringLiteral,
    ExpectedIntegerLiteral,
    InvalidI32(String),
    ExpectedFieldNumber,
    InvalidFieldNumber(String),
    FieldNumberOutOfRange { value: u64, max: u32 },
    ExpectedSemicolon,
    UnterminatedBraceBlock,
    UnterminatedFieldOptions,
    UnexpectedTopLevelDeclaration,
    UnterminatedMessageBlock,
    UnterminatedOneofBlock,
    UnterminatedExtendBlock,
    ExpectedEnumValueOrOption,
    UnterminatedEnumBlock,
    UnterminatedGroupBlock,
}

/// Error produced while lexing or parsing a `.proto` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtoParseError {
    pub line: usize,
    pub column: usize,
    pub kind: ProtoParseErrorKind,
}

impl ProtoParseError {
    fn new(line: usize, column: usize, kind: ProtoParseErrorKind) -> Self {
        Self { line, column, kind }
    }
}

impl fmt::Display for ProtoParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}@{}:{}", self.kind, self.line, self.column)
    }
}

impl std::error::Error for ProtoParseError {}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TokenKind {
    Ident(String),
    Number(String),
    Str(String),
    Symbol(char),
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokenKind,
    line: usize,
    column: usize,
}

fn tokenize(source: &str) -> Result<Vec<Token>, ProtoParseError> {
    let mut tokens = Vec::new();
    let chars: Vec<(usize, char)> = source.char_indices().collect();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut column = 1usize;

    let advance_char = |ch: char, line: &mut usize, column: &mut usize| {
        if ch == '\n' {
            *line += 1;
            *column = 1;
        } else {
            *column += 1;
        }
    };

    while i < chars.len() {
        let (_, ch) = chars[i];

        if ch.is_whitespace() {
            advance_char(ch, &mut line, &mut column);
            i += 1;
            continue;
        }

        // Line comment
        if ch == '/' && chars.get(i + 1).is_some_and(|&(_, next)| next == '/') {
            while i < chars.len() {
                let (_, c) = chars[i];
                i += 1;
                if c == '\n' {
                    line += 1;
                    column = 1;
                    break;
                }
                column += 1;
            }
            continue;
        }

        // Block comment
        if ch == '/' && chars.get(i + 1).is_some_and(|&(_, next)| next == '*') {
            let start_line = line;
            let start_col = column;
            i += 2;
            column += 2;
            let mut closed = false;
            while i < chars.len() {
                let (_, c) = chars[i];
                if c == '*' && chars.get(i + 1).is_some_and(|&(_, next)| next == '/') {
                    i += 2;
                    column += 2;
                    closed = true;
                    break;
                }
                advance_char(c, &mut line, &mut column);
                i += 1;
            }
            if !closed {
                return Err(ProtoParseError::new(start_line, start_col, ProtoParseErrorKind::UnterminatedBlockComment));
            }
            continue;
        }

        // String literal (with adjacent string literal concatenation)
        if ch == '"' || ch == '\'' {
            let start_line = line;
            let start_col = column;
            let quote = ch;
            let mut value = String::new();
            i += 1;
            column += 1;
            let mut closed = false;
            while i < chars.len() {
                let (_, c) = chars[i];
                if c == quote {
                    i += 1;
                    column += 1;
                    closed = true;
                    break;
                }
                if c == '\n' {
                    return Err(ProtoParseError::new(start_line, start_col, ProtoParseErrorKind::UnterminatedStringLiteral));
                }
                if c == '\\' {
                    i += 1;
                    column += 1;
                    let Some(&(_, esc)) = chars.get(i) else {
                        return Err(ProtoParseError::new(start_line, start_col, ProtoParseErrorKind::UnterminatedEscape));
                    };
                    match esc {
                        'n' => value.push('\n'),
                        'r' => value.push('\r'),
                        't' => value.push('\t'),
                        'a' => value.push('\x07'),
                        'b' => value.push('\x08'),
                        'f' => value.push('\x0C'),
                        'v' => value.push('\x0B'),
                        '\\' => value.push('\\'),
                        '\'' => value.push('\''),
                        '"' => value.push('"'),
                        '?' => value.push('?'),
                        'x' | 'X' => {
                            let mut hex = String::new();
                            for _ in 0..2 {
                                if let Some(&(_, d)) = chars.get(i + 1)
                                    && d.is_ascii_hexdigit()
                                {
                                    hex.push(d);
                                    i += 1;
                                    column += 1;
                                } else {
                                    break;
                                }
                            }
                            if let Ok(byte) = u8::from_str_radix(&hex, 16) {
                                value.push(byte as char);
                            }
                        }
                        'u' => {
                            let mut hex = String::new();
                            for _ in 0..4 {
                                if let Some(&(_, d)) = chars.get(i + 1)
                                    && d.is_ascii_hexdigit()
                                {
                                    hex.push(d);
                                    i += 1;
                                    column += 1;
                                } else {
                                    break;
                                }
                            }
                            if hex.len() == 4
                                && let Ok(cp) = u32::from_str_radix(&hex, 16)
                                && let Some(decoded) = char::from_u32(cp)
                            {
                                value.push(decoded);
                            }
                        }
                        'U' => {
                            let mut hex = String::new();
                            for _ in 0..8 {
                                if let Some(&(_, d)) = chars.get(i + 1)
                                    && d.is_ascii_hexdigit()
                                {
                                    hex.push(d);
                                    i += 1;
                                    column += 1;
                                } else {
                                    break;
                                }
                            }
                            if hex.len() == 8
                                && let Ok(cp) = u32::from_str_radix(&hex, 16)
                                && let Some(decoded) = char::from_u32(cp)
                            {
                                value.push(decoded);
                            }
                        }
                        d if matches!(d, '0'..='7') => {
                            let mut oct = String::new();
                            oct.push(d);
                            for _ in 0..2 {
                                if let Some(&(_, next_d)) = chars.get(i + 1)
                                    && matches!(next_d, '0'..='7')
                                {
                                    oct.push(next_d);
                                    i += 1;
                                    column += 1;
                                } else {
                                    break;
                                }
                            }
                            if let Ok(byte) = u8::from_str_radix(&oct, 8) {
                                value.push(byte as char);
                            }
                        }
                        other => value.push(other),
                    }
                    i += 1;
                    column += 1;
                } else {
                    value.push(c);
                    advance_char(c, &mut line, &mut column);
                    i += 1;
                }
            }
            if !closed {
                return Err(ProtoParseError::new(start_line, start_col, ProtoParseErrorKind::UnterminatedStringLiteral));
            }
            if let Some(Token {
                kind: TokenKind::Str(prev), ..
            }) = tokens.last_mut()
            {
                prev.push_str(&value);
            } else {
                tokens.push(Token {
                    kind: TokenKind::Str(value),
                    line: start_line,
                    column: start_col,
                });
            }
            continue;
        }

        // Identifier
        if ch.is_ascii_alphabetic() || ch == '_' {
            let start_byte = chars[i].0;
            let start_line = line;
            let start_col = column;
            let mut end_byte = start_byte + ch.len_utf8();
            i += 1;
            column += 1;
            while i < chars.len() {
                let (b, c) = chars[i];
                if c.is_ascii_alphanumeric() || c == '_' {
                    end_byte = b + c.len_utf8();
                    i += 1;
                    column += 1;
                } else {
                    break;
                }
            }
            tokens.push(Token {
                kind: TokenKind::Ident(source[start_byte..end_byte].to_string()),
                line: start_line,
                column: start_col,
            });
            continue;
        }

        // Number literal (decimal, hex, octal, float)
        if ch.is_ascii_digit() {
            let start_byte = chars[i].0;
            let start_line = line;
            let start_col = column;
            let mut end_byte = start_byte + ch.len_utf8();
            i += 1;
            column += 1;
            while i < chars.len() {
                let (b, c) = chars[i];
                if c.is_ascii_alphanumeric() || c == '.' || ((c == '+' || c == '-') && chars[i - 1].1.eq_ignore_ascii_case(&'e')) {
                    end_byte = b + c.len_utf8();
                    i += 1;
                    column += 1;
                } else {
                    break;
                }
            }
            tokens.push(Token {
                kind: TokenKind::Number(source[start_byte..end_byte].to_string()),
                line: start_line,
                column: start_col,
            });
            continue;
        }

        // Punctuation / symbols
        if matches!(ch, '{' | '}' | '(' | ')' | '[' | ']' | '<' | '>' | ';' | ',' | '=' | ':' | '.' | '-' | '+') {
            tokens.push(Token {
                kind: TokenKind::Symbol(ch),
                line,
                column,
            });
            i += 1;
            column += 1;
            continue;
        }

        return Err(ProtoParseError::new(line, column, ProtoParseErrorKind::UnexpectedChar(ch)));
    }

    Ok(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, pos: 0 }
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn peek_n(&self, offset: usize) -> Option<&Token> {
        self.tokens.get(self.pos + offset)
    }

    fn next(&mut self) -> Option<Token> {
        let tok = self.tokens.get(self.pos).cloned();
        if tok.is_some() {
            self.pos += 1;
        }
        tok
    }

    fn eof_err(&self, kind: ProtoParseErrorKind) -> ProtoParseError {
        if let Some(tok) = self.tokens.last() {
            ProtoParseError::new(tok.line, tok.column, kind)
        } else {
            ProtoParseError::new(1, 1, kind)
        }
    }

    fn err_here(&self, kind: ProtoParseErrorKind) -> ProtoParseError {
        if let Some(tok) = self.peek() {
            ProtoParseError::new(tok.line, tok.column, kind)
        } else {
            self.eof_err(kind)
        }
    }

    fn peek_ident_is(&self, expected: &str) -> bool {
        matches!(self.peek(), Some(Token { kind: TokenKind::Ident(id), .. }) if id == expected)
    }

    fn peek_symbol_is(&self, expected: char) -> bool {
        matches!(self.peek(), Some(Token { kind: TokenKind::Symbol(c), .. }) if *c == expected)
    }

    fn eat_symbol(&mut self, expected: char) -> bool {
        if self.peek_symbol_is(expected) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect_symbol(&mut self, expected: char) -> Result<(), ProtoParseError> {
        if self.eat_symbol(expected) {
            Ok(())
        } else {
            Err(self.err_here(ProtoParseErrorKind::ExpectedSymbol(expected)))
        }
    }

    fn expect_ident(&mut self) -> Result<String, ProtoParseError> {
        match self.next() {
            Some(Token {
                kind: TokenKind::Ident(id), ..
            }) => Ok(id),
            Some(tok) => Err(ProtoParseError::new(tok.line, tok.column, ProtoParseErrorKind::ExpectedIdentifier)),
            None => Err(self.eof_err(ProtoParseErrorKind::ExpectedIdentifier)),
        }
    }

    fn expect_string(&mut self) -> Result<String, ProtoParseError> {
        match self.next() {
            Some(Token { kind: TokenKind::Str(s), .. }) => Ok(s),
            Some(tok) => Err(ProtoParseError::new(tok.line, tok.column, ProtoParseErrorKind::ExpectedStringLiteral)),
            None => Err(self.eof_err(ProtoParseErrorKind::ExpectedStringLiteral)),
        }
    }

    fn parse_dotted_name(&mut self, allow_leading_dot: bool) -> Result<String, ProtoParseError> {
        let mut name = String::new();
        if allow_leading_dot && self.eat_symbol('.') {
            name.push('.');
        }
        name.push_str(&self.expect_ident()?);
        while self.eat_symbol('.') {
            name.push('.');
            name.push_str(&self.expect_ident()?);
        }
        Ok(name)
    }

    fn parse_i32_literal(&mut self) -> Result<i32, ProtoParseError> {
        let neg = self.eat_symbol('-');
        if !neg {
            let _ = self.eat_symbol('+');
        }
        let Some(tok) = self.next() else {
            return Err(self.eof_err(ProtoParseErrorKind::ExpectedIntegerLiteral));
        };
        let TokenKind::Number(raw) = tok.kind else {
            return Err(ProtoParseError::new(tok.line, tok.column, ProtoParseErrorKind::ExpectedIntegerLiteral));
        };
        parse_proto_i32(&raw, neg).ok_or_else(|| ProtoParseError::new(tok.line, tok.column, ProtoParseErrorKind::InvalidI32(raw)))
    }

    fn parse_u32_field_number(&mut self) -> Result<u32, ProtoParseError> {
        let Some(tok) = self.next() else {
            return Err(self.eof_err(ProtoParseErrorKind::ExpectedFieldNumber));
        };
        let TokenKind::Number(raw) = tok.kind else {
            return Err(ProtoParseError::new(tok.line, tok.column, ProtoParseErrorKind::ExpectedFieldNumber));
        };
        let val = parse_proto_u64(&raw).ok_or_else(|| ProtoParseError::new(tok.line, tok.column, ProtoParseErrorKind::InvalidFieldNumber(raw)))?;
        if val == 0 || val > super::wire::MAX_FIELD_NUMBER as u64 {
            return Err(ProtoParseError::new(
                tok.line,
                tok.column,
                ProtoParseErrorKind::FieldNumberOutOfRange {
                    value: val,
                    max: super::wire::MAX_FIELD_NUMBER,
                },
            ));
        }
        Ok(val as u32)
    }

    fn skip_semicolon_statement(&mut self) -> Result<(), ProtoParseError> {
        let mut paren_depth = 0usize;
        let mut bracket_depth = 0usize;
        let mut brace_depth = 0usize;
        while let Some(tok) = self.next() {
            match tok.kind {
                TokenKind::Symbol('(') => paren_depth += 1,
                TokenKind::Symbol(')') => paren_depth = paren_depth.saturating_sub(1),
                TokenKind::Symbol('[') => bracket_depth += 1,
                TokenKind::Symbol(']') => bracket_depth = bracket_depth.saturating_sub(1),
                TokenKind::Symbol('{') => brace_depth += 1,
                TokenKind::Symbol('}') => brace_depth = brace_depth.saturating_sub(1),
                TokenKind::Symbol(';') if paren_depth == 0 && bracket_depth == 0 && brace_depth == 0 => {
                    return Ok(());
                }
                _ => {}
            }
        }
        Err(self.eof_err(ProtoParseErrorKind::ExpectedSemicolon))
    }

    fn skip_brace_block(&mut self) -> Result<(), ProtoParseError> {
        self.expect_symbol('{')?;
        let mut depth = 1usize;
        while let Some(tok) = self.next() {
            match tok.kind {
                TokenKind::Symbol('{') => depth += 1,
                TokenKind::Symbol('}') => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(());
                    }
                }
                _ => {}
            }
        }
        Err(self.eof_err(ProtoParseErrorKind::UnterminatedBraceBlock))
    }

    fn parse_field_options_for_packed(&mut self) -> Result<Option<bool>, ProtoParseError> {
        let mut packed = None;
        if !self.eat_symbol('[') {
            return Ok(packed);
        }

        let mut bracket_depth = 1usize;
        let mut paren_depth = 0usize;
        let mut brace_depth = 0usize;
        while let Some(tok) = self.peek().cloned() {
            if bracket_depth == 1 && paren_depth == 0 && brace_depth == 0 && matches!(&tok.kind, TokenKind::Ident(id) if id == "packed") {
                self.pos += 1;
                if self.eat_symbol('=') {
                    if self.peek_ident_is("true") {
                        self.pos += 1;
                        packed = Some(true);
                    } else if self.peek_ident_is("false") {
                        self.pos += 1;
                        packed = Some(false);
                    }
                }
                continue;
            }
            self.pos += 1;
            match tok.kind {
                TokenKind::Symbol('[') => bracket_depth += 1,
                TokenKind::Symbol(']') => {
                    bracket_depth -= 1;
                    if bracket_depth == 0 {
                        return Ok(packed);
                    }
                }
                TokenKind::Symbol('(') => paren_depth += 1,
                TokenKind::Symbol(')') => paren_depth = paren_depth.saturating_sub(1),
                TokenKind::Symbol('{') => brace_depth += 1,
                TokenKind::Symbol('}') => brace_depth = brace_depth.saturating_sub(1),
                _ => {}
            }
        }
        Err(self.eof_err(ProtoParseErrorKind::UnterminatedFieldOptions))
    }

    fn parse_file(&mut self) -> Result<ParsedProtoFile, ProtoParseError> {
        let mut syntax = ProtoSyntax::default();
        let mut package = None;
        let mut imports = Vec::new();
        let mut items = Vec::new();

        while let Some(tok) = self.peek() {
            match &tok.kind {
                TokenKind::Symbol(';') => {
                    self.pos += 1;
                }
                TokenKind::Ident(kw)
                    if kw == "syntax"
                        && matches!(
                            self.peek_n(1),
                            Some(Token {
                                kind: TokenKind::Symbol('='),
                                ..
                            })
                        ) =>
                {
                    self.pos += 2;
                    let ver = self.expect_string()?;
                    syntax = match ver.as_str() {
                        "proto3" => ProtoSyntax::Proto3,
                        "proto2" => ProtoSyntax::Proto2,
                        _ => ProtoSyntax::Proto2,
                    };
                    self.expect_symbol(';')?;
                }
                TokenKind::Ident(kw)
                    if kw == "edition"
                        && matches!(
                            self.peek_n(1),
                            Some(Token {
                                kind: TokenKind::Symbol('='),
                                ..
                            })
                        ) =>
                {
                    self.pos += 2;
                    let _ver = self.expect_string()?;
                    syntax = ProtoSyntax::Edition;
                    self.expect_symbol(';')?;
                }
                TokenKind::Ident(kw) if kw == "package" => {
                    self.pos += 1;
                    package = Some(self.parse_dotted_name(false)?);
                    self.expect_symbol(';')?;
                }
                TokenKind::Ident(kw) if kw == "import" => {
                    self.pos += 1;
                    if self.peek_ident_is("public") || self.peek_ident_is("weak") || self.peek_ident_is("option") {
                        self.pos += 1;
                    }
                    let path = self.expect_string()?;
                    imports.push(path);
                    self.expect_symbol(';')?;
                }
                TokenKind::Ident(kw) if kw == "option" => {
                    self.skip_semicolon_statement()?;
                }
                TokenKind::Ident(kw) if kw == "service" => {
                    self.pos += 1;
                    let _name = self.expect_ident()?;
                    self.skip_brace_block()?;
                }
                TokenKind::Ident(kw) if kw == "message" => {
                    items.push(ProtoItem::Message(self.parse_message()?));
                }
                TokenKind::Ident(kw) if kw == "enum" => {
                    items.push(ProtoItem::Enum(self.parse_enum()?));
                }
                TokenKind::Ident(kw) if kw == "extend" => {
                    items.push(ProtoItem::Extend(self.parse_extend()?));
                }
                _ => {
                    return Err(self.err_here(ProtoParseErrorKind::UnexpectedTopLevelDeclaration));
                }
            }
        }

        Ok(ParsedProtoFile {
            syntax,
            package,
            imports,
            items,
        })
    }

    fn parse_message(&mut self) -> Result<ProtoAstMessage, ProtoParseError> {
        self.pos += 1; // "message"
        let name = self.expect_ident()?;
        self.expect_symbol('{')?;
        let mut msg = ProtoAstMessage {
            name,
            fields: Vec::new(),
            oneofs: Vec::new(),
            nested_messages: Vec::new(),
            nested_enums: Vec::new(),
            extends: Vec::new(),
            groups: Vec::new(),
        };

        while let Some(tok) = self.peek() {
            match &tok.kind {
                TokenKind::Symbol('}') => {
                    self.pos += 1;
                    return Ok(msg);
                }
                TokenKind::Symbol(';') => {
                    self.pos += 1;
                }
                TokenKind::Ident(kw) if kw == "message" && self.is_block_keyword_ahead() => {
                    msg.nested_messages.push(self.parse_message()?);
                }
                TokenKind::Ident(kw) if kw == "enum" && self.is_block_keyword_ahead() => {
                    msg.nested_enums.push(self.parse_enum()?);
                }
                TokenKind::Ident(kw) if kw == "oneof" && self.is_block_keyword_ahead() => {
                    msg.oneofs.push(self.parse_oneof()?);
                }
                TokenKind::Ident(kw) if kw == "extend" && self.is_extend_ahead() => {
                    msg.extends.push(self.parse_extend()?);
                }
                TokenKind::Ident(kw) if kw == "option" || kw == "reserved" || kw == "extensions" => {
                    self.skip_semicolon_statement()?;
                }
                _ => match self.parse_field_or_group(true)? {
                    FieldOrGroup::Field(field) => msg.fields.push(field),
                    FieldOrGroup::Group(group) => msg.groups.push(group),
                },
            }
        }

        Err(self.eof_err(ProtoParseErrorKind::UnterminatedMessageBlock))
    }

    fn is_block_keyword_ahead(&self) -> bool {
        matches!(self.peek_n(1), Some(Token { kind: TokenKind::Ident(_), .. }))
            && matches!(
                self.peek_n(2),
                Some(Token {
                    kind: TokenKind::Symbol('{'),
                    ..
                })
            )
    }

    fn is_extend_ahead(&self) -> bool {
        let mut idx = 1usize;
        if matches!(
            self.peek_n(idx),
            Some(Token {
                kind: TokenKind::Symbol('.'),
                ..
            })
        ) {
            idx += 1;
        }
        if !matches!(self.peek_n(idx), Some(Token { kind: TokenKind::Ident(_), .. })) {
            return false;
        }
        idx += 1;
        while matches!(
            self.peek_n(idx),
            Some(Token {
                kind: TokenKind::Symbol('.'),
                ..
            })
        ) {
            idx += 1;
            if !matches!(self.peek_n(idx), Some(Token { kind: TokenKind::Ident(_), .. })) {
                return false;
            }
            idx += 1;
        }
        matches!(
            self.peek_n(idx),
            Some(Token {
                kind: TokenKind::Symbol('{'),
                ..
            })
        )
    }

    fn parse_oneof(&mut self) -> Result<ProtoAstOneof, ProtoParseError> {
        self.pos += 1; // "oneof"
        let name = self.expect_ident()?;
        self.expect_symbol('{')?;
        let mut fields = Vec::new();
        while let Some(tok) = self.peek() {
            match &tok.kind {
                TokenKind::Symbol('}') => {
                    self.pos += 1;
                    return Ok(ProtoAstOneof { name, fields });
                }
                TokenKind::Symbol(';') => {
                    self.pos += 1;
                }
                TokenKind::Ident(kw) if kw == "option" => {
                    self.skip_semicolon_statement()?;
                }
                _ => match self.parse_field_or_group(true)? {
                    FieldOrGroup::Field(field) => fields.push(field),
                    FieldOrGroup::Group(group) => {
                        // Treat group inside oneof by creating synthetic message field
                        fields.push(ProtoAstField {
                            label: group.label,
                            field_type: ProtoAstFieldType::Named(group.name.clone()),
                            name: group.name.to_ascii_lowercase(),
                            number: group.number,
                            packed: None,
                        });
                    }
                },
            }
        }
        Err(self.eof_err(ProtoParseErrorKind::UnterminatedOneofBlock))
    }

    fn parse_extend(&mut self) -> Result<ProtoAstExtend, ProtoParseError> {
        self.pos += 1; // "extend"
        let target = self.parse_dotted_name(true)?;
        self.expect_symbol('{')?;
        let mut fields = Vec::new();
        let mut groups = Vec::new();
        while let Some(tok) = self.peek() {
            match &tok.kind {
                TokenKind::Symbol('}') => {
                    self.pos += 1;
                    return Ok(ProtoAstExtend { target, fields, groups });
                }
                TokenKind::Symbol(';') => {
                    self.pos += 1;
                }
                _ => match self.parse_field_or_group(true)? {
                    FieldOrGroup::Field(field) => fields.push(field),
                    FieldOrGroup::Group(group) => groups.push(group),
                },
            }
        }
        Err(self.eof_err(ProtoParseErrorKind::UnterminatedExtendBlock))
    }

    fn parse_enum(&mut self) -> Result<ProtoAstEnum, ProtoParseError> {
        self.pos += 1; // "enum"
        let name = self.expect_ident()?;
        self.expect_symbol('{')?;
        let mut allow_alias = false;
        let mut values = Vec::new();

        while let Some(tok) = self.peek() {
            match &tok.kind {
                TokenKind::Symbol('}') => {
                    self.pos += 1;
                    return Ok(ProtoAstEnum { name, allow_alias, values });
                }
                TokenKind::Symbol(';') => {
                    self.pos += 1;
                }
                TokenKind::Ident(kw) if kw == "option" => {
                    self.pos += 1;
                    if self.peek_ident_is("allow_alias") {
                        self.pos += 1;
                        if self.eat_symbol('=') {
                            if self.peek_ident_is("true") {
                                allow_alias = true;
                            } else if self.peek_ident_is("false") {
                                allow_alias = false;
                            }
                        }
                    }
                    self.skip_semicolon_statement()?;
                }
                TokenKind::Ident(kw) if kw == "reserved" => {
                    self.pos += 1;
                    self.skip_semicolon_statement()?;
                }
                TokenKind::Ident(_) => {
                    let val_name = self.expect_ident()?;
                    self.expect_symbol('=')?;
                    let number = self.parse_i32_literal()?;
                    let _ = self.parse_field_options_for_packed()?;
                    self.expect_symbol(';')?;
                    values.push((val_name, number));
                }
                _ => {
                    return Err(self.err_here(ProtoParseErrorKind::ExpectedEnumValueOrOption));
                }
            }
        }

        Err(self.eof_err(ProtoParseErrorKind::UnterminatedEnumBlock))
    }

    fn parse_field_or_group(&mut self, allow_group: bool) -> Result<FieldOrGroup, ProtoParseError> {
        let label = if self.peek_ident_is("optional") && !self.next_is_field_name_and_eq() {
            self.pos += 1;
            Some(ProtoFieldLabel::Optional)
        } else if self.peek_ident_is("required") && !self.next_is_field_name_and_eq() {
            self.pos += 1;
            Some(ProtoFieldLabel::Required)
        } else if self.peek_ident_is("repeated") && !self.next_is_field_name_and_eq() {
            self.pos += 1;
            Some(ProtoFieldLabel::Repeated)
        } else {
            None
        };

        if allow_group
            && self.peek_ident_is("group")
            && matches!(self.peek_n(1), Some(Token { kind: TokenKind::Ident(_), .. }))
            && matches!(
                self.peek_n(2),
                Some(Token {
                    kind: TokenKind::Symbol('='),
                    ..
                })
            )
        {
            self.pos += 1; // "group"
            let group_name = self.expect_ident()?;
            self.expect_symbol('=')?;
            let number = self.parse_u32_field_number()?;
            let _ = self.parse_field_options_for_packed()?;
            // Parse `{ ... }` using message body logic
            let body = self.parse_group_body(&group_name)?;
            return Ok(FieldOrGroup::Group(ProtoAstGroup {
                label,
                name: group_name,
                number,
                message: body,
            }));
        }

        let field_type = if self.peek_ident_is("map")
            && matches!(
                self.peek_n(1),
                Some(Token {
                    kind: TokenKind::Symbol('<'),
                    ..
                })
            ) {
            self.pos += 1; // "map"
            self.expect_symbol('<')?;
            let key = self.parse_dotted_name(true)?;
            self.expect_symbol(',')?;
            let value = self.parse_dotted_name(true)?;
            self.expect_symbol('>')?;
            ProtoAstFieldType::Map { key, value }
        } else {
            ProtoAstFieldType::Named(self.parse_dotted_name(true)?)
        };

        let name = self.expect_ident()?;
        self.expect_symbol('=')?;
        let number = self.parse_u32_field_number()?;
        let packed = self.parse_field_options_for_packed()?;
        self.expect_symbol(';')?;

        Ok(FieldOrGroup::Field(ProtoAstField {
            label,
            field_type,
            name,
            number,
            packed,
        }))
    }

    fn next_is_field_name_and_eq(&self) -> bool {
        // Distinguish `optional int32 x = 1;` (false) from `int32 optional = 1;` (already consumed type, so wouldn't apply)
        // or edge case `optional = 1;` inside oneof/invalid.
        matches!(
            self.peek_n(1),
            Some(Token {
                kind: TokenKind::Symbol('='),
                ..
            })
        )
    }

    fn parse_group_body(&mut self, name: &str) -> Result<ProtoAstMessage, ProtoParseError> {
        self.expect_symbol('{')?;
        let mut msg = ProtoAstMessage {
            name: name.to_string(),
            fields: Vec::new(),
            oneofs: Vec::new(),
            nested_messages: Vec::new(),
            nested_enums: Vec::new(),
            extends: Vec::new(),
            groups: Vec::new(),
        };

        while let Some(tok) = self.peek() {
            match &tok.kind {
                TokenKind::Symbol('}') => {
                    self.pos += 1;
                    return Ok(msg);
                }
                TokenKind::Symbol(';') => {
                    self.pos += 1;
                }
                TokenKind::Ident(kw) if kw == "message" && self.is_block_keyword_ahead() => {
                    msg.nested_messages.push(self.parse_message()?);
                }
                TokenKind::Ident(kw) if kw == "enum" && self.is_block_keyword_ahead() => {
                    msg.nested_enums.push(self.parse_enum()?);
                }
                TokenKind::Ident(kw) if kw == "oneof" && self.is_block_keyword_ahead() => {
                    msg.oneofs.push(self.parse_oneof()?);
                }
                TokenKind::Ident(kw) if kw == "extend" && self.is_extend_ahead() => {
                    msg.extends.push(self.parse_extend()?);
                }
                TokenKind::Ident(kw) if kw == "option" || kw == "reserved" || kw == "extensions" => {
                    self.skip_semicolon_statement()?;
                }
                _ => match self.parse_field_or_group(true)? {
                    FieldOrGroup::Field(field) => msg.fields.push(field),
                    FieldOrGroup::Group(group) => msg.groups.push(group),
                },
            }
        }

        Err(self.eof_err(ProtoParseErrorKind::UnterminatedGroupBlock))
    }
}

enum FieldOrGroup {
    Field(ProtoAstField),
    Group(ProtoAstGroup),
}

fn parse_proto_u64(raw: &str) -> Option<u64> {
    if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).ok()
    } else if raw.len() > 1 && raw.starts_with('0') && raw.bytes().all(|b| matches!(b, b'0'..=b'7')) {
        u64::from_str_radix(&raw[1..], 8).ok()
    } else {
        raw.parse::<u64>().ok()
    }
}

fn parse_proto_i32(raw: &str, neg: bool) -> Option<i32> {
    let mag = parse_proto_u64(raw)?;
    if neg {
        if mag == (i32::MAX as u64) + 1 {
            Some(i32::MIN)
        } else if mag <= i32::MAX as u64 {
            Some(-(mag as i32))
        } else {
            None
        }
    } else if mag <= i32::MAX as u64 {
        Some(mag as i32)
    } else {
        None
    }
}

/// Parses a single `.proto` file into a [`ParsedProtoFile`] AST.
pub fn parse_proto_file(source: &str) -> Result<ParsedProtoFile, ProtoParseError> {
    let tokens = tokenize(source)?;
    let mut parser = Parser::new(tokens);
    parser.parse_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proto3_messages_enums_maps_oneofs_and_options() {
        let src = r#"
            syntax = "proto3";
            package demo.v1;
            import "google/protobuf/timestamp.proto";
            import public "other" "file.proto";

            /* Block comment with Unicode: 日本語 */
            enum Status {
                option allow_alias = true;
                STATUS_UNSPECIFIED = 0;
                STATUS_ACTIVE = 1;
                STATUS_LEGACY = -0x01;
                STATUS_ALIAS = 1;
            }

            message Envelope {
                reserved 100, 200 to max;
                reserved "old_field";

                message Header {
                    string trace_id = 1;
                }

                Header header = 1;
                repeated sint32 deltas = 2 [packed = true];
                map<string, int64> attrs = 3;
                oneof body {
                    string text = 4 [json_name = "textBody"];
                    bytes raw = 5;
                }
                Status status = 6;
            }

            service Echo {
                rpc Send (Envelope) returns (Envelope) {
                    option deprecated = true;
                }
            }
        "#;

        let parsed = parse_proto_file(src).unwrap();
        assert_eq!(parsed.syntax, ProtoSyntax::Proto3);
        assert_eq!(parsed.package.as_deref(), Some("demo.v1"));
        assert_eq!(parsed.imports, vec!["google/protobuf/timestamp.proto", "otherfile.proto"]);
        assert_eq!(parsed.items.len(), 2);

        let ProtoItem::Enum(en) = &parsed.items[0] else {
            panic!("expected enum");
        };
        assert_eq!(en.name, "Status");
        assert!(en.allow_alias);
        assert_eq!(
            en.values,
            vec![
                ("STATUS_UNSPECIFIED".to_string(), 0),
                ("STATUS_ACTIVE".to_string(), 1),
                ("STATUS_LEGACY".to_string(), -1),
                ("STATUS_ALIAS".to_string(), 1),
            ]
        );

        let ProtoItem::Message(msg) = &parsed.items[1] else {
            panic!("expected message");
        };
        assert_eq!(msg.name, "Envelope");
        assert_eq!(msg.nested_messages.len(), 1);
        assert_eq!(msg.fields.len(), 4);
        assert_eq!(msg.fields[1].packed, Some(true));
        assert_eq!(
            msg.fields[2].field_type,
            ProtoAstFieldType::Map {
                key: "string".to_string(),
                value: "int64".to_string(),
            }
        );
        assert_eq!(msg.oneofs.len(), 1);
        assert_eq!(msg.oneofs[0].name, "body");
        assert_eq!(msg.oneofs[0].fields.len(), 2);
    }

    #[test]
    fn parses_message_and_oneof_options_cleanly() {
        let src = r#"
            syntax = "proto2";

            message WithOptions {
                option deprecated = true;
                option message_set_wire_format = true;
                option (custom.ext) = { a: 1 };

                oneof choice {
                    option (custom.oneof_ext) = "hello";
                    option deprecated = true;
                    string a = 1;
                    int32 b = 2;
                }
            }
        "#;

        let parsed = parse_proto_file(src).unwrap();
        let ProtoItem::Message(msg) = &parsed.items[0] else {
            panic!("expected message");
        };
        assert_eq!(msg.name, "WithOptions");
        assert_eq!(msg.oneofs.len(), 1);
        assert_eq!(msg.oneofs[0].fields.len(), 2);
    }

    #[test]
    fn parses_proto2_groups_and_extend_blocks() {
        let src = r#"
            syntax = "proto2";
            package legacy;

            message Outer {
                extensions 100 to 199;
                optional group Items = 1 {
                    required uint32 id = 1;
                    optional string name = 2 [default = "none"];
                }
            }

            extend Outer {
                optional sint64 extra_val = 101;
            }
        "#;

        let parsed = parse_proto_file(src).unwrap();
        assert_eq!(parsed.syntax, ProtoSyntax::Proto2);
        let ProtoItem::Message(msg) = &parsed.items[0] else {
            panic!("expected message");
        };
        assert_eq!(msg.groups.len(), 1);
        assert_eq!(msg.groups[0].name, "Items");
        assert_eq!(msg.groups[0].number, 1);
        assert_eq!(msg.groups[0].message.fields.len(), 2);

        let ProtoItem::Extend(ext) = &parsed.items[1] else {
            panic!("expected extend");
        };
        assert_eq!(ext.target, "Outer");
        assert_eq!(ext.fields[0].name, "extra_val");
        assert_eq!(ext.fields[0].number, 101);
    }

    #[test]
    fn rejects_arbitrary_invalid_utf8_slicing_safely_and_reports_line_col() {
        let src = "syntax = \"proto3\";\n// 日本語コメント\nmessage Bad { invalid_syntax; }\n";
        let err = parse_proto_file(src).unwrap_err();
        assert_eq!(err.line, 3);
    }
}
