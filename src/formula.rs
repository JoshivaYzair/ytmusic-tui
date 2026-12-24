//! Las fórmulas de las animaciones propias, como `sin(x / 8 + t) * bass`.
//!
//! Se traducen una vez a una lista de pasos, que se repite en cada celda. No tienen bucles ni memoria: lo
//! que tarda una es siempre lo mismo, y no puede bloquear la aplicación.

use std::f32::consts::{PI, TAU};

use crate::scene::{noise, unit};

/// Los nombres que caben en una animación, entre los que hay y los que se definan.
pub const SLOTS: usize = 64;
/// Los números que puede tener a medias.
const DEPTH: usize = 32;
/// Los pasos de una fórmula.
const MOST: usize = 400;

/// Los valores de los nombres, en el orden en que los conoce `Compiler`.
pub type Slots = [f32; SLOTS];

#[derive(Debug, Clone, Copy)]
enum Step {
    Number(f32),
    Get(usize),
    Set(usize),
    One(fn(f32) -> f32),
    Two(fn(f32, f32) -> f32),
    Three(fn(f32, f32, f32) -> f32),
}

/// Una fórmula lista para usarse.
#[derive(Debug, Clone)]
pub struct Code(Box<[Step]>);

impl Code {
    /// Lo que vale. Lo que no es un número, como dividir cero entre cero, vale 0.
    pub fn run(&self, slots: &mut Slots) -> f32 {
        let mut stack = [0.0; DEPTH];
        let mut top = 0;
        // `Compiler` ya ha comprobado que caben.
        for step in &self.0 {
            match *step {
                Step::Number(n) => {
                    stack[top] = n;
                    top += 1;
                }
                Step::Get(slot) => {
                    stack[top] = slots[slot];
                    top += 1;
                }
                Step::Set(slot) => {
                    top -= 1;
                    slots[slot] = stack[top];
                }
                Step::One(f) => stack[top - 1] = f(stack[top - 1]),
                Step::Two(f) => {
                    top -= 1;
                    stack[top - 1] = f(stack[top - 1], stack[top]);
                }
                Step::Three(f) => {
                    top -= 2;
                    stack[top - 1] = f(stack[top - 1], stack[top], stack[top + 1]);
                }
            }
        }
        if top == 0 || !stack[0].is_finite() { 0.0 } else { stack[0] }
    }
}

/// Las funciones: su nombre, cuántos números llevan y lo que hacen.
const FUNCTIONS: [(&str, Step); 25] = [
    // Primero las que tienen el mismo nombre con más números.
    ("rand", Step::One(|a| unit(whole(a), 0))),
    ("rand", Step::Two(|a, b| unit(whole(a), whole(b)))),
    ("rand", Step::Three(|a, b, c| unit(whole(a) ^ whole(c).wrapping_mul(977), whole(b)))),
    ("noise", Step::One(|a| noise(a, 0.0))),
    ("noise", Step::Two(noise)),
    ("sin", Step::One(f32::sin)),
    ("cos", Step::One(f32::cos)),
    ("tan", Step::One(f32::tan)),
    ("abs", Step::One(f32::abs)),
    ("floor", Step::One(f32::floor)),
    ("ceil", Step::One(f32::ceil)),
    ("round", Step::One(f32::round)),
    ("fract", Step::One(|a| a - a.floor())),
    ("sqrt", Step::One(|a| a.max(0.0).sqrt())),
    ("exp", Step::One(f32::exp)),
    ("log", Step::One(f32::ln)),
    ("not", Step::One(|a| truth(a == 0.0))),
    ("min", Step::Two(f32::min)),
    ("max", Step::Two(f32::max)),
    ("hypot", Step::Two(f32::hypot)),
    // En vueltas, de 0 a 1, como `a`.
    ("angle", Step::Two(|x, y| y.atan2(x) / TAU + 0.5)),
    ("clamp", Step::Three(|a, low, high| a.max(low).min(high))),
    ("mix", Step::Three(|a, b, share| a + (b - a) * share)),
    ("smooth", Step::Three(smooth)),
    ("if", Step::Three(|test, yes, no| if test == 0.0 { no } else { yes })),
];

fn whole(a: f32) -> u32 {
    a.floor() as i32 as u32
}

fn truth(yes: bool) -> f32 {
    if yes { 1.0 } else { 0.0 }
}

/// De 0 a 1 mientras `x` va de `from` a `to`, sin esquinas.
fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let part = ((x - from) / (to - from)).clamp(0.0, 1.0);
    part * part * (3.0 - 2.0 * part)
}

/// Lo que va entre dos números, de lo que se hace lo último a lo que se hace lo primero.
type Between = (&'static str, fn(f32, f32) -> f32);
const LEVELS: [&[Between]; 5] = [
    &[("or", |a, b| truth(a != 0.0 || b != 0.0))],
    &[("and", |a, b| truth(a != 0.0 && b != 0.0))],
    &[
        ("<=", |a, b| truth(a <= b)),
        (">=", |a, b| truth(a >= b)),
        ("==", |a, b| truth(a == b)),
        ("!=", |a, b| truth(a != b)),
        ("<", |a, b| truth(a < b)),
        (">", |a, b| truth(a > b)),
    ],
    &[("+", |a, b| a + b), ("-", |a, b| a - b)],
    // El resto siempre es positivo: así, lo que se mueve da la vuelta también hacia la izquierda.
    &[("*", |a, b| a * b), ("/", |a, b| a / b), ("%", f32::rem_euclid)],
];

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f32),
    Name(String),
    Sign(&'static str),
    /// Un `;` o el final de una línea.
    End,
}

/// Traduce las fórmulas de una animación. Lo que define una lo pueden usar las siguientes.
#[derive(Debug)]
pub struct Compiler {
    /// Los nombres que hay; su sitio es su posición en `Slots`.
    names: Vec<String>,
    /// Los que son de la aplicación: no se pueden cambiar.
    known: usize,
    used: Vec<bool>,
}

impl Compiler {
    pub fn new(known: &[&str]) -> Self {
        let names: Vec<String> = known.iter().map(|name| (*name).into()).collect();
        Self { known: names.len(), used: vec![false; names.len()], names }
    }

    /// Si alguna fórmula usa este nombre.
    pub fn uses(&self, name: &str) -> bool {
        self.names.iter().position(|n| n == name).is_some_and(|at| self.used[at])
    }

    /// Una fórmula. Antes puede llevar definiciones, como `a = x / w; a * a`.
    pub fn formula(&mut self, text: &str) -> Result<Code, String> {
        self.compile(text, true)
    }

    /// Solo definiciones, para las fórmulas que vengan después.
    pub fn definitions(&mut self, text: &str) -> Result<Code, String> {
        self.compile(text, false)
    }

    fn compile(&mut self, text: &str, value: bool) -> Result<Code, String> {
        let mut parser = Parser { tokens: tokens(text)?, at: 0, steps: Vec::new(), depth: 0, nested: 0, names: self };
        loop {
            while parser.take(&Token::End) {}
            let define = match (parser.tokens.get(parser.at), parser.tokens.get(parser.at + 1)) {
                (Some(Token::Name(name)), Some(Token::Sign("="))) => name.clone(),
                (None, _) if value => return Err("falta decir cuánto vale".into()),
                (None, _) => break,
                _ if !value => return Err("aquí solo van definiciones, como a = x / w".into()),
                _ => {
                    parser.expression(0)?;
                    while parser.take(&Token::End) {}
                    if parser.at < parser.tokens.len() {
                        return Err(format!("sobra algo a partir de {}", parser.here()));
                    }
                    break;
                }
            };
            parser.at += 2;
            parser.expression(0)?;
            let slot = parser.names.define(&define)?;
            parser.push(Step::Set(slot))?;
            if parser.at < parser.tokens.len() && !parser.take(&Token::End) {
                return Err(format!("sobra algo a partir de {}", parser.here()));
            }
        }
        Ok(Code(parser.steps.into()))
    }

    fn define(&mut self, name: &str) -> Result<usize, String> {
        if FUNCTIONS.iter().any(|(f, _)| *f == name) || ["pi", "and", "or"].contains(&name) {
            return Err(format!("«{name}» ya es otra cosa: llámalo de otra forma"));
        }
        match self.names.iter().position(|n| n == name) {
            Some(at) if at < self.known => Err(format!("«{name}» ya es otra cosa: llámalo de otra forma")),
            Some(at) => Ok(at),
            None if self.names.len() == SLOTS => Err("hay demasiados nombres".into()),
            None => {
                self.names.push(name.into());
                self.used.push(true);
                Ok(self.names.len() - 1)
            }
        }
    }
}

struct Parser<'a> {
    tokens: Vec<Token>,
    at: usize,
    steps: Vec<Step>,
    /// Los números que quedan a medias.
    depth: usize,
    /// Los paréntesis que hay abiertos.
    nested: usize,
    names: &'a mut Compiler,
}

impl Parser<'_> {
    fn take(&mut self, token: &Token) -> bool {
        let there = self.tokens.get(self.at) == Some(token);
        self.at += usize::from(there);
        there
    }

    /// Lo que viene ahora, para un aviso.
    fn here(&self) -> String {
        match self.tokens.get(self.at) {
            Some(Token::Number(n)) => format!("«{n}»"),
            Some(Token::Name(name)) => format!("«{name}»"),
            Some(Token::Sign(sign)) => format!("«{sign}»"),
            Some(Token::End) | None => "el final".into(),
        }
    }

    fn push(&mut self, step: Step) -> Result<(), String> {
        let number = |back: usize| match self.steps.iter().rev().nth(back) {
            Some(Step::Number(n)) => Some(*n),
            _ => None,
        };
        // Lo que siempre da lo mismo se calcula ya.
        let (takes, fixed) = match step {
            Step::Number(_) | Step::Get(_) => {
                self.depth += 1;
                (0, None)
            }
            Step::Set(_) => {
                self.depth -= 1;
                (0, None)
            }
            Step::One(f) => (1, number(0).map(f)),
            Step::Two(f) => (2, number(1).zip(number(0)).map(|(a, b)| f(a, b))),
            Step::Three(f) => (3, number(2).zip(number(1)).zip(number(0)).map(|((a, b), c)| f(a, b, c))),
        };
        if let Some(fixed) = fixed {
            self.steps.truncate(self.steps.len() - takes);
            self.steps.push(Step::Number(fixed));
        } else {
            self.steps.push(step);
        }
        self.depth -= usize::from(takes > 1) + usize::from(takes > 2);
        if self.depth > DEPTH || self.steps.len() > MOST {
            return Err("es demasiado larga".into());
        }
        Ok(())
    }

    /// Lo que se une con los signos de `LEVELS[level]`, o de los siguientes.
    fn expression(&mut self, level: usize) -> Result<(), String> {
        let Some(signs) = LEVELS.get(level) else { return self.signed() };
        self.expression(level + 1)?;
        loop {
            let found = match self.tokens.get(self.at) {
                Some(Token::Sign(sign)) => signs.iter().find(|(s, _)| s == sign),
                Some(Token::Name(name)) => signs.iter().find(|(s, _)| s == name),
                _ => None,
            };
            let Some((_, does)) = found else { return Ok(()) };
            self.at += 1;
            self.expression(level + 1)?;
            self.push(Step::Two(*does))?;
        }
    }

    /// Un número con su signo.
    fn signed(&mut self) -> Result<(), String> {
        if self.take(&Token::Sign("-")) {
            self.nested(Self::signed)?;
            return self.push(Step::One(|a| -a));
        }
        self.take(&Token::Sign("+"));
        self.single()?;
        if self.take(&Token::Sign("^")) {
            // `2 ^ -1` y `2 ^ 3 ^ 2`, de derecha a izquierda.
            self.nested(Self::signed)?;
            self.push(Step::Two(f32::powf))?;
        }
        Ok(())
    }

    fn single(&mut self) -> Result<(), String> {
        let here = self.here();
        let token = self.tokens.get(self.at).cloned();
        self.at += 1;
        match token {
            Some(Token::Number(n)) => self.push(Step::Number(n)),
            Some(Token::Sign("(")) => {
                self.nested(|parser| parser.expression(0))?;
                self.close()
            }
            Some(Token::Name(name)) if self.take(&Token::Sign("(")) => self.call(&name),
            Some(Token::Name(name)) if name == "pi" => self.push(Step::Number(PI)),
            Some(Token::Name(name)) => {
                let Some(slot) = self.names.names.iter().position(|n| *n == name) else {
                    let all = self.names.names.join(", ");
                    return Err(if FUNCTIONS.iter().any(|(f, _)| *f == name) {
                        format!("detrás de «{name}» van paréntesis, como {name}(x)")
                    } else {
                        format!("no conozco «{name}». Hay: {all} y pi")
                    });
                };
                self.names.used[slot] = true;
                self.push(Step::Get(slot))
            }
            _ => Err(format!("falta algo antes de {here}")),
        }
    }

    fn call(&mut self, name: &str) -> Result<(), String> {
        let mut count = 0;
        if !self.take(&Token::Sign(")")) {
            loop {
                self.nested(|parser| parser.expression(0))?;
                count += 1;
                if !self.take(&Token::Sign(",")) {
                    break;
                }
            }
            self.close()?;
        }
        let takes = |step: &Step| match step {
            Step::One(_) => 1,
            Step::Two(_) => 2,
            _ => 3,
        };
        let mut known = FUNCTIONS.iter().filter(|(f, _)| *f == name).peekable();
        if known.peek().is_none() {
            let mut all: Vec<&str> = FUNCTIONS.iter().map(|(f, _)| *f).collect();
            all.dedup();
            return Err(format!("no conozco la función «{name}». Hay: {}", all.join(", ")));
        }
        let wanted: Vec<String> = known.clone().map(|(_, step)| takes(step).to_string()).collect();
        let Some((_, step)) = known.find(|(_, step)| takes(step) == count) else {
            return Err(format!("dentro de {name}(…) van {} valores, y hay {count}", wanted.join(" o ")));
        };
        self.push(*step)
    }

    fn close(&mut self) -> Result<(), String> {
        if self.take(&Token::Sign(")")) {
            Ok(())
        } else {
            Err(format!("falta cerrar un paréntesis antes de {}", self.here()))
        }
    }

    /// Un paréntesis dentro de otro, sin que haya tantos que no quepan.
    fn nested(&mut self, read: impl FnOnce(&mut Self) -> Result<(), String>) -> Result<(), String> {
        const NESTED: usize = 60;
        if self.nested == NESTED {
            return Err("tiene demasiados paréntesis".into());
        }
        self.nested += 1;
        let result = read(self);
        self.nested -= 1;
        result
    }
}

fn tokens(text: &str) -> Result<Vec<Token>, String> {
    const SIGNS: [&str; 17] = ["<=", ">=", "==", "!=", "<", ">", "=", "+", "-", "*", "/", "%", "^", "(", ")", ",", ";"];
    let mut all: Vec<Token> = Vec::new();
    let mut open = 0;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let until = |more: fn(char) -> bool| rest.find(|c| !more(c)).unwrap_or(rest.len());
        let size;
        if c == '#' {
            size = until(|c| c != '\n');
        } else if c == '\n' {
            size = 1;
            // Una fórmula puede seguir en la línea siguiente.
            let goes_on = matches!(all.last(), Some(Token::Sign(sign)) if *sign != ")");
            if open == 0 && !goes_on {
                all.push(Token::End);
            }
        } else if c.is_whitespace() {
            size = c.len_utf8();
        } else if c.is_ascii_digit() || (c == '.' && rest[1..].starts_with(|c: char| c.is_ascii_digit())) {
            size = until(|c| c.is_ascii_digit() || c == '.');
            let number = &rest[..size];
            all.push(Token::Number(number.parse().map_err(|_| format!("«{number}» no es un número"))?));
        } else if c.is_alphabetic() || c == '_' {
            size = until(|c| c.is_alphanumeric() || c == '_');
            all.push(Token::Name(rest[..size].into()));
        } else if let Some(sign) = SIGNS.iter().find(|sign| rest.starts_with(**sign)) {
            size = sign.len();
            open += i32::from(*sign == "(") - i32::from(*sign == ")");
            all.push(if *sign == ";" { Token::End } else { Token::Sign(sign) });
        } else {
            return Err(format!("no entiendo «{c}»"));
        }
        rest = &rest[size..];
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(text: &str) -> Result<f32, String> {
        let mut slots = [0.0; SLOTS];
        (slots[0], slots[1]) = (3.0, 4.0);
        Compiler::new(&["x", "y"]).formula(text).map(|code| code.run(&mut slots))
    }

    #[test]
    fn it_calculates_like_on_paper() {
        for (text, expected) in [
            ("1 + 2 * 3", 7.0),
            ("(1 + 2) * 3", 9.0),
            ("10 - 4 - 3", 3.0),
            ("2 ^ 3 ^ 2", 512.0),
            ("-2 ^ 2", -4.0),
            ("2 ^ -1", 0.5),
            ("-7 % 5", 3.0),
            ("x * x + y * y", 25.0),
            ("hypot(x, y)", 5.0),
            ("if(x < y and not(x == 2), 10, 20)", 10.0),
            ("x > y or y >= 4", 1.0),
            ("clamp(9, 0, 1) + min(2, 1) + max(.5, 0.25)", 2.5),
            ("a = x + 1\nb = a * 2; b + a", 12.0),
            ("a = x +\n 1 # uno más\n\n a", 4.0),
            ("mix(10, 20, 0.5) + fract(2.25)", 15.25),
            ("0 / 0", 0.0),
            ("smooth(0, 2, 1)", 0.5),
            ("round(100 * angle(-1, 0))", 100.0),
            ("rand(x) == rand(3.9) and rand(x) != rand(y) and rand(1, 2) != rand(2, 1)", 1.0),
        ] {
            let found = value(text).unwrap_or_else(|e| panic!("{text}: {e}"));
            assert!((found - expected).abs() < 0.001, "{text} = {found}");
        }
    }

    #[test]
    fn mistakes_are_explained() {
        for (text, expected) in [
            ("", "falta decir cuánto vale"),
            ("1 +", "falta algo antes de el final"),
            ("(1 + 2", "falta cerrar un paréntesis"),
            ("1 2", "sobra algo a partir de «2»"),
            ("0,5", "sobra algo a partir de «,»"),
            ("z * 2", "no conozco «z». Hay: x, y y pi"),
            ("sin", "van paréntesis"),
            ("seno(x)", "no conozco la función «seno»"),
            ("sin(1, 2)", "van 1 valores, y hay 2"),
            ("rand()", "van 1 o 2 o 3 valores, y hay 0"),
            ("x = 2; x", "«x» ya es otra cosa"),
            ("sin = 2; 1", "«sin» ya es otra cosa"),
            ("1.2.3", "no es un número"),
            ("x & y", "no entiendo «&»"),
        ] {
            let error = value(text).unwrap_err();
            assert!(error.contains(expected), "{text:?} -> {error}");
        }
        // Ni las larguísimas ni las muy enredadas pueden con ella.
        for long in
            ["(".repeat(5000), "-".repeat(5000), "x+".repeat(5000) + "1", "(x+".repeat(50) + "1" + &")".repeat(50)]
        {
            assert!(value(&long).is_err());
        }
        assert!(Compiler::new(&[]).definitions("a = 1; a").unwrap_err().contains("solo van definiciones"));
        let mut names = Compiler::new(&["x"]);
        let many: String = (0..SLOTS).map(|n| format!("n{n} = 1;")).collect();
        assert!(names.definitions(&many).unwrap_err().contains("demasiados nombres"));
    }

    #[test]
    fn it_knows_what_is_used() {
        let mut names = Compiler::new(&["x", "bass"]);
        names.definitions("a = x").unwrap();
        assert!(names.uses("x") && !names.uses("bass"));
        names.formula("a * bass").unwrap();
        assert!(names.uses("bass"));
    }
}
