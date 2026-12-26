//! Kompilator jednoprzebiegowy. `repeat` rozwija się od razu, a `each press`
//! ma stałą górną granicę, dlatego każdy skrypt kończy pracę i jego koszt
//! znamy przed uruchomieniem. Limit zależy wyłącznie od treści skryptu, nigdy
//! od zegara, więc wszystkie procesy podejmują tę samą decyzję.
use super::{Error, Knob, PRESSES, Uses, run::Row};
use crate::desk::media::{HEIGHT, WIDTH};
use crate::t;
use std::f32::consts::{PI, TAU};
use std::ops::Range;

pub(super) type Reg = u16;

/// Najcięższy przyjęty skrypt zajmuje mniej niż 1 ms na klatkę, do 3% rdzenia
/// z AVX2. Bez AVX2 jest to dwa razy więcej.
const MAX_COST: u32 = 2500;
const MAX_STEPS: usize = 1500;
/// Ogranicza samo rozwijanie pustych, zagnieżdżonych powtórzeń.
const MAX_STATEMENTS: u32 = 5000;
const MAX_DEPTH: u32 = 40;
const MAX_REPEAT: f32 = 32.;
pub(super) const MAX_KNOBS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Code {
    Copy,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Min,
    Max,
    Pow,
    Less,
    LessEqual,
    Equal,
    Not,
    Truth,
    Select,
    Mix,
    Smooth,
    Clamp,
    Abs,
    Floor,
    Fract,
    Sqrt,
    Exp,
    Sin,
    Cos,
    Wave,
    Triangle,
    Length,
    Angle,
    Random,
    Noise,
    Noise3,
    Hsv,
    Palette,
}

impl Code {
    /// Zmierzony czas jednego wiersza w dziesiątkach nanosekund.
    fn cost(self) -> u32 {
        match self {
            Self::Mod => 3,
            Self::Sin | Self::Cos | Self::Wave | Self::Exp => 4,
            Self::Angle | Self::Random => 5,
            Self::Pow | Self::Noise => 10,
            Self::Hsv => 15,
            Self::Noise3 => 20,
            Self::Palette => 26,
            Self::Smooth | Self::Triangle | Self::Length => 2,
            _ => 1,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Step {
    pub code: Code,
    pub out: Reg,
    pub args: [Reg; 3],
}

/// Rejestry, które wypełnia program uruchamiający, a nie skrypt.
pub(super) mod input {
    use super::Reg;
    pub const X: Reg = 0;
    pub const Y: Reg = 1;
    pub const TIME: Reg = 2;
    pub const SIZE: Reg = 3;
    pub const ALONG: Reg = 4;
    pub const DIRECTION: Reg = 5;
    pub const AUDIO: Reg = 6;
    pub const COLOR1: Reg = 7;
    pub const COLOR2: Reg = 10;
    pub const PRESS: Reg = 13;
    pub const KNOBS: Reg = 16;
    pub const COUNT: Reg = KNOBS + super::MAX_KNOBS as Reg;
}

#[derive(Debug)]
pub(super) struct Compiled {
    pub name: String,
    pub knobs: Vec<Knob>,
    pub uses: Uses,
    /// Kroki niezależne od wiersza i naciśnięć, liczone raz na klatkę.
    pub once: Vec<Step>,
    pub rows: Vec<Step>,
    /// Fragmenty `rows` powtarzane dla każdego naciśnięcia.
    pub loops: Vec<Range<usize>>,
    /// Stan początkowy rejestrów razem ze stałymi.
    pub regs: Vec<Row>,
    pub channels: [Reg; 4],
    /// Część dopuszczalnego kosztu, 0–1.
    pub load: f32,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Word(String),
    Number(f32),
    Color([f32; 3]),
    Text(String),
    Sign(&'static str),
    Line,
    End,
}

impl std::fmt::Display for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Word(word) => f.write_str(word),
            Self::Number(value) => write!(f, "{value}"),
            Self::Color(_) => f.write_str("#"),
            Self::Text(text) => write!(f, "\"{text}\""),
            Self::Sign(sign) => f.write_str(sign),
            Self::Line | Self::End => f.write_str(t!("scripts.error.line_end")),
        }
    }
}

const SIGNS: [&str; 17] = [
    "<=", ">=", "==", "!=", "<", ">", "=", "+", "-", "*", "/", "%", "(", ")", "{", "}", ",",
];

fn tokens(source: &str) -> Result<Vec<(Token, usize)>, Error> {
    let mut list = Vec::new();
    let mut open = 0_u32;
    for (n, text) in source.lines().enumerate() {
        let line = n + 1;
        let mut rest = text;
        loop {
            rest = rest.trim_start();
            let Some(first) = rest.chars().next() else {
                break;
            };
            if rest.starts_with("//") {
                break;
            }
            let length =
                |accept: fn(char) -> bool| rest.find(|c: char| !accept(c)).unwrap_or(rest.len());
            let (token, size) = if first == '"' {
                let end = rest[1..]
                    .find('"')
                    .ok_or_else(|| Error::new(line, t!("scripts.error.quote")))?;
                (Token::Text(rest[1..=end].trim().to_owned()), end + 2)
            } else if first == '#' {
                let digits = rest.get(1..7).unwrap_or_default();
                let value = u32::from_str_radix(digits, 16)
                    .ok()
                    .filter(|_| digits.chars().all(|c| c.is_ascii_hexdigit()))
                    .ok_or_else(|| Error::new(line, t!("scripts.error.hex")))?;
                let color = [16, 8, 0].map(|by| (value >> by & 255) as f32 / 255.);
                (Token::Color(color), 7)
            } else if first.is_ascii_digit() || first == '.' {
                let size = length(|c| c.is_ascii_digit() || c == '.');
                let value = rest[..size].parse::<f32>().ok().filter(|v| *v <= 1e6);
                let value = value
                    .ok_or_else(|| Error::new(line, t!("scripts.error.number", &rest[..size])))?;
                (Token::Number(value), size)
            } else if first.is_alphabetic() || first == '_' {
                // Kropka należy do nazwy, bo jedyne takie to press.x, press.y i press.age.
                let size = length(|c| c.is_alphanumeric() || c == '_' || c == '.');
                (Token::Word(rest[..size].to_owned()), size)
            } else {
                let sign = SIGNS.iter().find(|sign| rest.starts_with(**sign));
                let sign =
                    sign.ok_or_else(|| Error::new(line, t!("scripts.error.unexpected", first)))?;
                match *sign {
                    "(" => open += 1,
                    ")" => open = open.saturating_sub(1),
                    _ => {}
                }
                (Token::Sign(sign), sign.len())
            };
            list.push((token, line));
            rest = &rest[size..];
        }
        // W nawiasie wyrażenie może ciągnąć się przez kilka wierszy.
        if open == 0 {
            list.push((Token::Line, line));
        }
    }
    let line = source.lines().count().max(1);
    list.push((Token::Line, line));
    list.push((Token::End, line));
    Ok(list)
}

#[derive(Clone, Copy, Debug)]
enum Value {
    Number(Reg),
    Color([Reg; 3]),
}

struct Variable {
    name: String,
    value: Value,
    /// Zmienna sprzed pętli naciśnięć, zapisywana w miejscu przy każdym obiegu.
    pinned: bool,
}

struct Compiler {
    tokens: Vec<(Token, usize)>,
    at: usize,
    depth: u32,
    statements: u32,
    cost: u32,
    /// Trwa treść `each press`.
    pressing: bool,
    variables: Vec<Variable>,
    constants: Vec<(f32, Reg)>,
    /// Czy rejestr zależy od wiersza mapy albo naciśnięcia.
    varies: Vec<bool>,
    result: Compiled,
}

pub(super) fn compile(source: &str) -> Result<Compiled, Error> {
    let mut varies = vec![false; input::COUNT as usize];
    for reg in [
        input::Y,
        input::ALONG,
        input::PRESS,
        input::PRESS + 1,
        input::PRESS + 2,
    ] {
        varies[reg as usize] = true;
    }
    let mut compiler = Compiler {
        tokens: tokens(source)?,
        at: 0,
        depth: 0,
        statements: 0,
        cost: 0,
        pressing: false,
        variables: Vec::new(),
        constants: Vec::new(),
        varies,
        result: Compiled {
            name: String::new(),
            knobs: Vec::new(),
            uses: Uses::default(),
            once: Vec::new(),
            rows: Vec::new(),
            loops: Vec::new(),
            regs: vec![[0.; WIDTH]; input::COUNT as usize],
            channels: [0; 4],
            load: 0.,
        },
    };
    compiler.block(false)?;
    let Some(Value::Color([r, g, b])) = compiler.variable("color").map(|v| v.value) else {
        return Err(compiler.error(t!("scripts.error.no_color")));
    };
    let alpha = match compiler.variable("alpha").map(|v| v.value) {
        Some(Value::Number(reg)) => reg,
        Some(Value::Color(_)) => return Err(compiler.error(t!("scripts.error.alpha"))),
        None => compiler.constant(1.),
    };
    let mut result = compiler.result;
    result.channels = [r, g, b, alpha];
    result.load = compiler.cost as f32 / MAX_COST as f32;
    Ok(result)
}

impl Compiler {
    fn peek(&self) -> &Token {
        &self.tokens[self.at].0
    }

    fn next(&mut self) -> Token {
        let token = self.peek().clone();
        // Znacznik końca zostaje na miejscu, więc indeks nigdy nie ucieka.
        self.at = (self.at + 1).min(self.tokens.len() - 1);
        token
    }

    fn error(&self, text: impl Into<String>) -> Error {
        Error::new(self.tokens[self.at].1, text)
    }

    /// Błąd dotyczący przeczytanego już elementu.
    fn error_before(&self, text: impl Into<String>) -> Error {
        Error::new(self.tokens[self.at.saturating_sub(1)].1, text)
    }

    fn unexpected(&self) -> Error {
        self.error(t!("scripts.error.unexpected", self.peek()))
    }

    fn take(&mut self, sign: &str) -> bool {
        let found = matches!(self.peek(), Token::Sign(s) if *s == sign);
        if found {
            self.next();
        }
        found
    }

    fn expect(&mut self, sign: &str) -> Result<(), Error> {
        if self.take(sign) {
            return Ok(());
        }
        // Niezamknięty nawias wskazujemy w jego wierszu, a nie w następnym.
        Err(self.error_before(t!("scripts.error.expected", sign, self.peek())))
    }

    fn word(&mut self, expected: &str) -> Result<(), Error> {
        if matches!(self.peek(), Token::Word(word) if word == expected) {
            self.next();
            return Ok(());
        }
        Err(self.error(t!("scripts.error.expected", expected, self.peek())))
    }

    fn text(&mut self) -> Result<String, Error> {
        match self.next() {
            Token::Text(text) if !text.is_empty() && text.chars().count() <= 120 => Ok(text),
            _ => Err(self.error_before(t!("scripts.error.text"))),
        }
    }

    fn number(&mut self) -> Result<f32, Error> {
        let sign = if self.take("-") { -1. } else { 1. };
        match self.next() {
            Token::Number(value) => Ok(sign * value),
            token => Err(self.error_before(t!("scripts.error.expected_number", token))),
        }
    }

    fn end_line(&mut self) -> Result<(), Error> {
        match self.peek() {
            Token::Line => {
                self.next();
                Ok(())
            }
            Token::End | Token::Sign("}") => Ok(()),
            _ => Err(self.unexpected()),
        }
    }

    fn block(&mut self, nested: bool) -> Result<(), Error> {
        loop {
            match self.peek() {
                Token::Line => {
                    self.next();
                }
                Token::Sign("}") if nested => {
                    self.next();
                    return Ok(());
                }
                Token::End if !nested => return Ok(()),
                Token::End => {
                    return Err(self.error(t!("scripts.error.expected", "}", self.peek())));
                }
                _ => {
                    self.statements += 1;
                    if self.statements > MAX_STATEMENTS || self.varies.len() > MAX_STEPS {
                        return Err(self.error(t!("scripts.error.too_heavy")));
                    }
                    self.statement()?;
                    self.end_line()?;
                }
            }
        }
    }

    fn statement(&mut self) -> Result<(), Error> {
        let Token::Word(word) = self.next() else {
            self.at -= 1;
            return Err(self.unexpected());
        };
        match word.as_str() {
            "name" => self.result.name = self.text()?,
            "slider" | "toggle" => self.knob(word == "toggle")?,
            "repeat" => self.repeat()?,
            "each" => self.each_press()?,
            _ => {
                if !matches!(self.peek(), Token::Sign("=")) {
                    return Err(self.error_before(t!("scripts.error.statement", word)));
                }
                if self.reserved(&word) {
                    return Err(self.error_before(t!("scripts.error.reserved", word)));
                }
                self.next();
                let value = self.expression(0)?;
                self.assign(word, value)?;
            }
        }
        Ok(())
    }

    fn knob(&mut self, toggle: bool) -> Result<(), Error> {
        if self.depth > 0 {
            return Err(self.error_before(t!("scripts.error.knob_place")));
        }
        let index = self.result.knobs.len();
        if index == MAX_KNOBS {
            return Err(self.error_before(t!("scripts.error.knobs", MAX_KNOBS)));
        }
        let Token::Word(id) = self.next() else {
            return Err(self.error_before(t!("scripts.error.knob_name")));
        };
        if self.reserved(&id) || self.variable(&id).is_some() {
            return Err(self.error_before(t!("scripts.error.reserved", id)));
        }
        let label = self.text()?;
        self.expect("=")?;
        let (start, from, to) = if toggle {
            let start = match self.next() {
                Token::Word(word) if word == "on" => 1.,
                Token::Word(word) if word == "off" => 0.,
                token => {
                    return Err(self.error_before(t!("scripts.error.expected", "on / off", token)));
                }
            };
            (start, 0., 1.)
        } else {
            let start = self.number()?;
            self.word("from")?;
            let from = self.number()?;
            self.word("to")?;
            (start, from, self.number()?)
        };
        if from >= to || !(from..=to).contains(&start) {
            return Err(self.error_before(t!("scripts.error.range")));
        }
        self.result.knobs.push(Knob {
            label,
            toggle,
            from,
            to,
            start: (start - from) / (to - from),
        });
        self.variables.push(Variable {
            name: id,
            value: Value::Number(input::KNOBS + index as Reg),
            pinned: false,
        });
        Ok(())
    }

    fn repeat(&mut self) -> Result<(), Error> {
        let Token::Word(name) = self.next() else {
            return Err(self.error_before(t!("scripts.error.repeat")));
        };
        if self.reserved(&name) || self.variable(&name).is_some() {
            return Err(self.error_before(t!("scripts.error.reserved", name)));
        }
        let count = self.number()?;
        if count.fract() != 0. || !(1.0..=MAX_REPEAT).contains(&count) {
            return Err(self.error_before(t!("scripts.error.repeat_range", MAX_REPEAT)));
        }
        self.expect("{")?;
        self.deeper()?;
        let start = self.at;
        for n in 0..count as usize {
            self.at = start;
            let known = self.variables.len();
            let value = Value::Number(self.constant(n as f32));
            self.variables.push(Variable {
                name: name.clone(),
                value,
                pinned: false,
            });
            self.block(true)?;
            self.variables.truncate(known);
        }
        self.depth -= 1;
        Ok(())
    }

    fn each_press(&mut self) -> Result<(), Error> {
        self.word("press")?;
        self.expect("{")?;
        if self.pressing {
            return Err(self.error_before(t!("scripts.error.press_nested")));
        }
        self.deeper()?;
        self.result.uses.presses = true;
        for name in self.assigned() {
            let Some(index) = self.variables.iter().position(|v| v.name == name) else {
                continue;
            };
            let copy = |this: &mut Self, from| {
                let out = this.register(true)?;
                this.push_row(Code::Copy, out, [from; 3])?;
                Ok(out)
            };
            let value = match self.variables[index].value {
                Value::Number(reg) => Value::Number(copy(self, reg)?),
                Value::Color([r, g, b]) => {
                    Value::Color([copy(self, r)?, copy(self, g)?, copy(self, b)?])
                }
            };
            self.variables[index].value = value;
            self.variables[index].pinned = true;
        }
        self.pressing = true;
        let known = self.variables.len();
        let start = self.result.rows.len();
        self.block(true)?;
        self.variables.truncate(known);
        self.variables.iter_mut().for_each(|v| v.pinned = false);
        self.result.loops.push(start..self.result.rows.len());
        self.pressing = false;
        self.depth -= 1;
        Ok(())
    }

    /// Nazwy po lewej stronie `=` do zamykającego nawiasu bloku.
    fn assigned(&self) -> Vec<String> {
        let mut names = Vec::new();
        let mut level = 0;
        for pair in self.tokens[self.at..].windows(2) {
            match (&pair[0].0, &pair[1].0) {
                (Token::Sign("{"), _) => level += 1,
                (Token::Sign("}"), _) if level == 0 => break,
                (Token::Sign("}"), _) => level -= 1,
                (Token::Word(name), Token::Sign("=")) if !names.contains(name) => {
                    names.push(name.clone());
                }
                _ => {}
            }
        }
        names
    }

    fn assign(&mut self, name: String, value: Value) -> Result<(), Error> {
        let Some(index) = self.variables.iter().position(|v| v.name == name) else {
            self.variables.push(Variable {
                name,
                value,
                pinned: false,
            });
            return Ok(());
        };
        if !self.variables[index].pinned {
            self.variables[index].value = value;
            return Ok(());
        }
        match (self.variables[index].value, value) {
            (Value::Number(out), Value::Number(from)) => {
                self.push_row(Code::Copy, out, [from; 3])?;
            }
            (Value::Color(out), Value::Color(from)) => {
                for (out, from) in out.into_iter().zip(from) {
                    self.push_row(Code::Copy, out, [from; 3])?;
                }
            }
            _ => return Err(self.error_before(t!("scripts.error.changed_kind", name))),
        }
        Ok(())
    }

    fn variable(&self, name: &str) -> Option<&Variable> {
        self.variables.iter().find(|v| v.name == name)
    }

    fn reserved(&self, name: &str) -> bool {
        const WORDS: [&str; 20] = [
            "x",
            "y",
            "time",
            "size",
            "along",
            "direction",
            "audio",
            "color1",
            "color2",
            "aspect",
            "pi",
            "tau",
            "black",
            "white",
            "and",
            "or",
            "not",
            "name",
            "press",
            "each",
        ];
        WORDS.contains(&name) || name.contains('.')
    }

    fn deeper(&mut self) -> Result<(), Error> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.error(t!("scripts.error.too_deep")));
        }
        Ok(())
    }

    fn register(&mut self, varies: bool) -> Result<Reg, Error> {
        if self.varies.len() >= MAX_STEPS {
            return Err(self.error_before(t!("scripts.error.too_heavy")));
        }
        self.varies.push(varies);
        self.result.regs.push([0.; WIDTH]);
        Ok((self.varies.len() - 1) as Reg)
    }

    /// Powtórzone wartości dzielą jeden rejestr.
    fn constant(&mut self, value: f32) -> Reg {
        if let Some((_, reg)) = self.constants.iter().find(|(v, _)| *v == value) {
            return *reg;
        }
        let reg = self.varies.len() as Reg;
        self.varies.push(false);
        self.result.regs.push([value; WIDTH]);
        self.constants.push((value, reg));
        reg
    }

    fn push_row(&mut self, code: Code, out: Reg, args: [Reg; 3]) -> Result<(), Error> {
        self.result.rows.push(Step { code, out, args });
        self.cost += code.cost() * if self.pressing { PRESSES as u32 } else { 1 };
        if self.cost > MAX_COST {
            return Err(self.error_before(t!("scripts.error.too_heavy")));
        }
        Ok(())
    }

    /// Krok niezależny od wiersza trafia przed pętlę, także z treści `each`.
    fn emit(&mut self, code: Code, args: [Reg; 3]) -> Result<Reg, Error> {
        let varies = args.iter().any(|reg| self.varies[*reg as usize]);
        let out = self.register(varies)?;
        if matches!(code, Code::Hsv | Code::Palette) {
            self.register(varies)?;
            self.register(varies)?;
        }
        if varies {
            self.push_row(code, out, args)?;
        } else {
            self.result.once.push(Step { code, out, args });
        }
        Ok(out)
    }

    fn one(&mut self, code: Code, a: Reg) -> Result<Reg, Error> {
        self.emit(code, [a; 3])
    }

    fn two(&mut self, code: Code, a: Reg, b: Reg) -> Result<Reg, Error> {
        self.emit(code, [a, b, b])
    }

    fn is_number(&self, value: Value) -> Result<Reg, Error> {
        match value {
            Value::Number(reg) => Ok(reg),
            Value::Color(_) => Err(self.error_before(t!("scripts.error.needs_number"))),
        }
    }

    /// Ta sama operacja na liczbie albo osobno na trzech składowych koloru.
    fn spread(
        &mut self,
        values: &[Value],
        mut step: impl FnMut(&mut Self, &[Reg]) -> Result<Reg, Error>,
    ) -> Result<Value, Error> {
        let channel = |i: usize| {
            values.iter().map(move |value| match value {
                Value::Number(reg) => *reg,
                Value::Color(regs) => regs[i],
            })
        };
        if values.iter().all(|v| matches!(v, Value::Number(_))) {
            let regs: Vec<_> = channel(0).collect();
            return Ok(Value::Number(step(self, &regs)?));
        }
        let mut color = [0; 3];
        for (i, out) in color.iter_mut().enumerate() {
            let regs: Vec<_> = channel(i).collect();
            *out = step(self, &regs)?;
        }
        Ok(Value::Color(color))
    }

    fn expression(&mut self, least: u8) -> Result<Value, Error> {
        self.deeper()?;
        let mut left = self.unary()?;
        loop {
            let (sign, level) = match self.peek() {
                Token::Word(word) if word == "or" => ("or", 1),
                Token::Word(word) if word == "and" => ("and", 2),
                Token::Sign(sign @ ("<" | ">" | "<=" | ">=" | "==" | "!=")) => (*sign, 3),
                Token::Sign(sign @ ("+" | "-")) => (*sign, 4),
                Token::Sign(sign @ ("*" | "/" | "%")) => (*sign, 5),
                _ => break,
            };
            if level <= least {
                break;
            }
            self.next();
            // Wyrażenie urwane po znaku działania trwa w następnym wierszu.
            while matches!(self.peek(), Token::Line) {
                self.next();
            }
            let right = self.expression(level)?;
            left = self.binary(sign, left, right)?;
        }
        self.depth -= 1;
        Ok(left)
    }

    fn binary(&mut self, sign: &str, left: Value, right: Value) -> Result<Value, Error> {
        let code = match sign {
            "+" => Code::Add,
            "-" => Code::Sub,
            "*" => Code::Mul,
            "/" => Code::Div,
            "%" => Code::Mod,
            _ => {
                let (a, b) = (self.is_number(left)?, self.is_number(right)?);
                let reg = match sign {
                    "<" => self.two(Code::Less, a, b)?,
                    ">" => self.two(Code::Less, b, a)?,
                    "<=" => self.two(Code::LessEqual, a, b)?,
                    ">=" => self.two(Code::LessEqual, b, a)?,
                    "==" => self.two(Code::Equal, a, b)?,
                    "!=" => {
                        let same = self.two(Code::Equal, a, b)?;
                        self.one(Code::Not, same)?
                    }
                    logic => {
                        let a = self.one(Code::Truth, a)?;
                        let b = self.one(Code::Truth, b)?;
                        let code = if logic == "and" { Code::Min } else { Code::Max };
                        self.two(code, a, b)?
                    }
                };
                return Ok(Value::Number(reg));
            }
        };
        self.spread(&[left, right], |this, v| this.two(code, v[0], v[1]))
    }

    fn unary(&mut self) -> Result<Value, Error> {
        if self.take("-") {
            let value = self.expression(5)?;
            let zero = self.constant(0.);
            return self.spread(&[value], |this, v| this.two(Code::Sub, zero, v[0]));
        }
        if matches!(self.peek(), Token::Word(word) if word == "not") {
            self.next();
            let value = self.expression(2)?;
            let reg = self.is_number(value)?;
            return Ok(Value::Number(self.one(Code::Not, reg)?));
        }
        match self.next() {
            Token::Number(value) => Ok(Value::Number(self.constant(value))),
            Token::Color(rgb) => Ok(Value::Color(rgb.map(|v| self.constant(v)))),
            Token::Sign("(") => {
                let value = self.expression(0)?;
                self.expect(")")?;
                Ok(value)
            }
            Token::Word(name) if self.take("(") => self.call(&name),
            Token::Word(name) => self.named(&name),
            Token::Line | Token::End => Err(self.error_before(t!("scripts.error.unfinished"))),
            token => Err(self.error_before(t!("scripts.error.unexpected", token))),
        }
    }

    fn named(&mut self, name: &str) -> Result<Value, Error> {
        if let Some(&Variable { value, pinned, .. }) = self.variable(name) {
            // Kolejny zapis zmienia rejestr w miejscu, więc odczyt robi kopię.
            return if pinned {
                self.spread(&[value], |this, v| this.one(Code::Copy, v[0]))
            } else {
                Ok(value)
            };
        }
        let uses = &mut self.result.uses;
        let triple = |reg: Reg| Value::Color([reg, reg + 1, reg + 2]);
        Ok(match name {
            "x" => Value::Number(input::X),
            "y" => Value::Number(input::Y),
            "time" => {
                uses.time = true;
                Value::Number(input::TIME)
            }
            "size" => {
                uses.size = true;
                Value::Number(input::SIZE)
            }
            "along" => {
                (uses.axis, uses.reverse) = (true, true);
                Value::Number(input::ALONG)
            }
            "direction" => {
                uses.reverse = true;
                Value::Number(input::DIRECTION)
            }
            "audio" => {
                uses.audio = true;
                Value::Number(input::AUDIO)
            }
            "color1" => {
                uses.color1 = true;
                triple(input::COLOR1)
            }
            "color2" => {
                uses.color2 = true;
                triple(input::COLOR2)
            }
            "press.x" | "press.y" | "press.age" if !self.pressing => {
                return Err(self.error_before(t!("scripts.error.press_outside", name)));
            }
            "press.x" => Value::Number(input::PRESS),
            "press.y" => Value::Number(input::PRESS + 1),
            "press.age" => Value::Number(input::PRESS + 2),
            "aspect" => Value::Number(self.constant(WIDTH as f32 / HEIGHT as f32)),
            "pi" => Value::Number(self.constant(PI)),
            "tau" => Value::Number(self.constant(TAU)),
            "black" => Value::Color([self.constant(0.); 3]),
            "white" => Value::Color([self.constant(1.); 3]),
            _ => return Err(self.error_before(t!("scripts.error.unknown", name))),
        })
    }

    fn call(&mut self, name: &str) -> Result<Value, Error> {
        let line = self.tokens[self.at - 1].1;
        let mut args = Vec::new();
        while !self.take(")") {
            if !args.is_empty() && !self.take(",") {
                self.expect(")")?;
            }
            args.push(self.expression(0)?);
        }
        let count = |expected: &[usize]| {
            if expected.contains(&args.len()) {
                return Ok(());
            }
            let list: Vec<_> = expected.iter().map(usize::to_string).collect();
            let text = t!(
                "scripts.error.arguments",
                name,
                list.join(" / "),
                args.len()
            );
            Err(Error::new(line, text))
        };
        let single = match name {
            "sin" => Some(Code::Sin),
            "cos" => Some(Code::Cos),
            "wave" => Some(Code::Wave),
            "triangle" => Some(Code::Triangle),
            "abs" => Some(Code::Abs),
            "floor" => Some(Code::Floor),
            "fract" => Some(Code::Fract),
            "sqrt" => Some(Code::Sqrt),
            "exp" => Some(Code::Exp),
            _ => None,
        };
        if let Some(code) = single {
            count(&[1])?;
            let reg = self.is_number(args[0])?;
            return Ok(Value::Number(self.one(code, reg)?));
        }
        // Te funkcje działają tak samo na liczbach i kolorach.
        match name {
            "min" | "max" => {
                count(&[2])?;
                let code = if name == "min" { Code::Min } else { Code::Max };
                return self.spread(&args, |this, v| this.two(code, v[0], v[1]));
            }
            "clamp" => {
                count(&[1, 3])?;
                return self.spread(&args, |this, v| {
                    if v.len() == 1 {
                        return this.one(Code::Clamp, v[0]);
                    }
                    let low = this.two(Code::Max, v[0], v[1])?;
                    this.two(Code::Min, low, v[2])
                });
            }
            "mix" => {
                count(&[3])?;
                self.is_number(args[2])?;
                return self.spread(&args, |this, v| this.emit(Code::Mix, [v[0], v[1], v[2]]));
            }
            "if" => {
                count(&[3])?;
                self.is_number(args[0])?;
                return self.spread(&args, |this, v| this.emit(Code::Select, [v[0], v[1], v[2]]));
            }
            _ => {}
        }
        let expected: &[usize] = match name {
            "palette" => &[1],
            "pow" | "step" | "length" | "angle" => &[2],
            "random" => &[1, 2],
            "noise" => &[1, 2, 3],
            "smoothstep" | "rgb" | "hsv" => &[3],
            "distance" => &[4],
            _ => return Err(Error::new(line, t!("scripts.error.function", name))),
        };
        count(expected)?;
        let mut regs = Vec::with_capacity(args.len());
        for value in args {
            regs.push(self.is_number(value)?);
        }
        let second = regs.get(1).copied();
        let reg = match name {
            "rgb" => return Ok(Value::Color([regs[0], regs[1], regs[2]])),
            "hsv" => {
                let out = self.emit(Code::Hsv, [regs[0], regs[1], regs[2]])?;
                return Ok(Value::Color([out, out + 1, out + 2]));
            }
            "palette" => {
                self.result.uses.palette = true;
                let out = self.one(Code::Palette, regs[0])?;
                return Ok(Value::Color([out, out + 1, out + 2]));
            }
            "pow" => self.two(Code::Pow, regs[0], regs[1])?,
            "step" => self.two(Code::LessEqual, regs[0], regs[1])?,
            "length" => self.two(Code::Length, regs[0], regs[1])?,
            "angle" => self.two(Code::Angle, regs[0], regs[1])?,
            "smoothstep" => self.emit(Code::Smooth, [regs[0], regs[1], regs[2]])?,
            "distance" => {
                // Koło na mapie pozostaje kołem, jednostką jest wysokość mapy.
                let dx = self.two(Code::Sub, regs[0], regs[2])?;
                let dy = self.two(Code::Sub, regs[1], regs[3])?;
                let aspect = self.constant(WIDTH as f32 / HEIGHT as f32);
                let dx = self.two(Code::Mul, dx, aspect)?;
                self.two(Code::Length, dx, dy)?
            }
            "random" | "noise" => {
                let second = match second {
                    Some(reg) => reg,
                    None => self.constant(0.),
                };
                match regs.get(2) {
                    Some(&third) => self.emit(Code::Noise3, [regs[0], second, third])?,
                    None if name == "noise" => self.two(Code::Noise, regs[0], second)?,
                    None => self.two(Code::Random, regs[0], second)?,
                }
            }
            _ => unreachable!("lista argumentów zna tylko powyższe funkcje"),
        };
        Ok(Value::Number(reg))
    }
}
