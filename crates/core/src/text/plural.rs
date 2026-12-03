//! The `Plural-Forms` expression of a catalog's header: a C expression of `n` that gives the index of the form.

/// A parsed expression. Arithmetic wraps and a division by zero gives 0, so no catalog can make it panic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plural {
    N,
    Number(u64),
    Not(Box<Self>),
    Binary(Op, Box<Self>, Box<Self>),
    If(Box<Self>, Box<Self>, Box<Self>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Or,
    And,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
}

/// How deep parentheses and conditions may nest: real rules nest a few levels, and a limit keeps a hostile header
/// from exhausting the stack.
const MAX_DEPTH: usize = 64;
/// How many terms an expression may hold: real rules hold a few dozen, and a long chain such as `1+1+…+n` nests as
/// deep as it is long, so evaluating or dropping it would exhaust the stack.
const MAX_NODES: usize = 256;

impl Plural {
    /// English's rule, and what a catalog without a usable header gets.
    #[must_use]
    pub fn english() -> Self {
        Self::Binary(Op::NotEqual, Box::new(Self::N), Box::new(Self::Number(1)))
    }

    /// Reads the expression after `plural=`; `None` when it is not one.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut parser = Parser {
            tokens: tokens(text)?,
            at: 0,
            depth: 0,
            nodes: 0,
        };
        let expression = parser.ternary()?;
        (parser.at == parser.tokens.len()).then_some(expression)
    }

    /// The index of the form for `n`.
    #[must_use]
    pub fn eval(&self, n: u64) -> u64 {
        match self {
            Self::N => n,
            Self::Number(value) => *value,
            Self::Not(inner) => u64::from(inner.eval(n) == 0),
            Self::If(test, then, otherwise) => {
                if test.eval(n) == 0 {
                    otherwise.eval(n)
                } else {
                    then.eval(n)
                }
            }
            Self::Binary(op, left, right) => {
                let (a, b) = (left.eval(n), right.eval(n));
                match op {
                    Op::Or => u64::from(a != 0 || b != 0),
                    Op::And => u64::from(a != 0 && b != 0),
                    Op::Equal => u64::from(a == b),
                    Op::NotEqual => u64::from(a != b),
                    Op::Less => u64::from(a < b),
                    Op::LessEqual => u64::from(a <= b),
                    Op::Greater => u64::from(a > b),
                    Op::GreaterEqual => u64::from(a >= b),
                    Op::Add => a.wrapping_add(b),
                    Op::Subtract => a.wrapping_sub(b),
                    Op::Multiply => a.wrapping_mul(b),
                    Op::Divide => a.checked_div(b).unwrap_or(0),
                    Op::Remainder => a.checked_rem(b).unwrap_or(0),
                }
            }
        }
    }
}

/// Reads `nplurals=…; plural=…;` from a `Plural-Forms` value.
#[must_use]
pub fn forms(value: &str) -> Option<(u64, Plural)> {
    let mut count = None;
    let mut rule = None;
    for part in value.split(';') {
        let Some((key, val)) = part.split_once('=') else {
            continue;
        };
        match key.trim() {
            "nplurals" => count = val.trim().parse::<u64>().ok(),
            "plural" => rule = Plural::parse(val),
            _ => {}
        }
    }
    Some((count.filter(|c| *c > 0)?, rule?))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token {
    N,
    Number(u64),
    Op(Op),
    Not,
    Question,
    Colon,
    Open,
    Close,
}

fn tokens(text: &str) -> Option<Vec<Token>> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        let next = bytes.get(i + 1).copied();
        let (token, len) = match (byte, next) {
            (b' ' | b'\t' | b'\n' | b'\r', _) => {
                i += 1;
                continue;
            }
            (b'0'..=b'9', _) => {
                let digits = bytes[i..].iter().take_while(|b| b.is_ascii_digit()).count();
                let number = text.get(i..i + digits)?.parse().ok()?;
                (Token::Number(number), digits)
            }
            (b'n', _) => (Token::N, 1),
            (b'|', Some(b'|')) => (Token::Op(Op::Or), 2),
            (b'&', Some(b'&')) => (Token::Op(Op::And), 2),
            (b'=', Some(b'=')) => (Token::Op(Op::Equal), 2),
            (b'!', Some(b'=')) => (Token::Op(Op::NotEqual), 2),
            (b'<', Some(b'=')) => (Token::Op(Op::LessEqual), 2),
            (b'>', Some(b'=')) => (Token::Op(Op::GreaterEqual), 2),
            (b'<', _) => (Token::Op(Op::Less), 1),
            (b'>', _) => (Token::Op(Op::Greater), 1),
            (b'+', _) => (Token::Op(Op::Add), 1),
            (b'-', _) => (Token::Op(Op::Subtract), 1),
            (b'*', _) => (Token::Op(Op::Multiply), 1),
            (b'/', _) => (Token::Op(Op::Divide), 1),
            (b'%', _) => (Token::Op(Op::Remainder), 1),
            (b'!', _) => (Token::Not, 1),
            (b'?', _) => (Token::Question, 1),
            (b':', _) => (Token::Colon, 1),
            (b'(', _) => (Token::Open, 1),
            (b')', _) => (Token::Close, 1),
            _ => return None,
        };
        out.push(token);
        i += len;
    }
    Some(out)
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    depth: usize,
    nodes: usize,
}

/// The binary operators by precedence, loosest first.
const LEVELS: [&[Op]; 6] = [
    &[Op::Or],
    &[Op::And],
    &[Op::Equal, Op::NotEqual],
    &[Op::Less, Op::LessEqual, Op::Greater, Op::GreaterEqual],
    &[Op::Add, Op::Subtract],
    &[Op::Multiply, Op::Divide, Op::Remainder],
];

impl Parser {
    fn peek(&self) -> Option<Token> {
        self.tokens.get(self.at).copied()
    }

    fn eat(&mut self, token: Token) -> bool {
        let found = self.peek() == Some(token);
        if found {
            self.at += 1;
        }
        found
    }

    fn deeper(&mut self) -> Option<()> {
        self.depth += 1;
        (self.depth <= MAX_DEPTH).then_some(())
    }

    /// Counts one more node of the tree, and refuses past [`MAX_NODES`].
    fn grow(&mut self) -> Option<()> {
        self.nodes += 1;
        (self.nodes <= MAX_NODES).then_some(())
    }

    fn ternary(&mut self) -> Option<Plural> {
        self.deeper()?;
        let test = self.binary(0)?;
        let result = if self.eat(Token::Question) {
            let then = self.ternary()?;
            if !self.eat(Token::Colon) {
                return None;
            }
            let otherwise = self.ternary()?;
            self.grow()?;
            Plural::If(Box::new(test), Box::new(then), Box::new(otherwise))
        } else {
            test
        };
        self.depth -= 1;
        Some(result)
    }

    fn binary(&mut self, level: usize) -> Option<Plural> {
        let Some(ops) = LEVELS.get(level) else {
            return self.unary();
        };
        let mut left = self.binary(level + 1)?;
        while let Some(Token::Op(op)) = self.peek() {
            if !ops.contains(&op) {
                break;
            }
            self.at += 1;
            let right = self.binary(level + 1)?;
            self.grow()?;
            left = Plural::Binary(op, Box::new(left), Box::new(right));
        }
        Some(left)
    }

    fn unary(&mut self) -> Option<Plural> {
        if self.eat(Token::Not) {
            self.deeper()?;
            let inner = self.unary()?;
            self.depth -= 1;
            self.grow()?;
            return Some(Plural::Not(Box::new(inner)));
        }
        match self.peek()? {
            Token::N => {
                self.grow()?;
                self.at += 1;
                Some(Plural::N)
            }
            Token::Number(value) => {
                self.grow()?;
                self.at += 1;
                Some(Plural::Number(value))
            }
            Token::Open => {
                self.at += 1;
                let inner = self.ternary()?;
                self.eat(Token::Close).then_some(inner)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Plural, forms};

    fn rule(header: &str) -> Plural {
        forms(header).map_or_else(Plural::english, |(_, rule)| rule)
    }

    #[test]
    fn reads_the_common_rules() {
        let polish = rule(
            "nplurals=3; plural=(n==1 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2);",
        );
        let picks: Vec<u64> = [1, 2, 4, 5, 12, 22, 25, 101, 102]
            .iter()
            .map(|n| polish.eval(*n))
            .collect();
        assert_eq!(picks, [0, 1, 1, 2, 2, 1, 2, 2, 1]);
        let german = rule("nplurals=2; plural=(n != 1);");
        assert_eq!((german.eval(1), german.eval(0), german.eval(7)), (0, 1, 1));
        let japanese = rule("nplurals=1; plural=0;");
        assert_eq!(japanese.eval(5), 0);
        let french = rule("nplurals=2; plural=(n > 1);");
        assert_eq!((french.eval(0), french.eval(1), french.eval(2)), (0, 0, 1));
        let negated = rule("nplurals=2; plural=!(n == 1);");
        assert_eq!((negated.eval(1), negated.eval(3)), (0, 1));
    }

    #[test]
    fn arithmetic_cannot_panic() {
        let odd = rule("nplurals=2; plural=n/0 + n%0 + (0-n)*n;");
        assert_eq!(odd.eval(3), 0u64.wrapping_sub(9));
    }

    #[test]
    fn refuses_what_is_not_an_expression() {
        for text in ["", "n ==", "(n", "n ? 1", "x", "n == 1)", "1 2"] {
            assert_eq!(Plural::parse(text), None, "{text:?}");
        }
        assert_eq!(forms("plural=n != 1;"), None);
        assert_eq!(forms("nplurals=0; plural=0;"), None);
        let deep = format!("{}n{}", "(".repeat(200), ")".repeat(200));
        assert_eq!(Plural::parse(&deep), None);
        let nots = format!("{}n", "!".repeat(200));
        assert_eq!(Plural::parse(&nots), None);
    }

    #[test]
    fn refuses_a_chain_too_long_to_evaluate() {
        let chain = format!("{}n", "1+".repeat(2_000_000));
        assert_eq!(Plural::parse(&chain), None);
        let short = format!("{}n", "1+".repeat(100));
        assert_eq!(Plural::parse(&short).map(|rule| rule.eval(1)), Some(101));
    }
}
