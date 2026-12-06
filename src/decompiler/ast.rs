//! Source AST with stable local identities shared by nested functions.
pub type VariableId = usize;
pub type Block = Vec<Statement>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variable {
    pub name: String,
    pub register: u16,
    pub fixed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub variables: Vec<Variable>,
    pub main: Function,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    pub id: usize,
    pub parameters: Vec<VariableId>,
    pub vararg: bool,
    pub body: Block,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expr {
    Nil,
    Bool(bool),
    Number(u32),
    String(Vec<u8>),
    Vararg,
    Global(String),
    Local(VariableId),
    Upvalue(VariableId),
    Paren(Box<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Call {
        function: Box<Expr>,
        method: Option<String>,
        args: Vec<Expr>,
    },
    Function(Function),
    Table(Vec<TableItem>),
    Binary(Binary, Box<Expr>, Box<Expr>),
    Concat(Vec<Expr>),
    Unary(Unary, Box<Expr>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableItem {
    pub key: Option<Expr>,
    pub value: Expr,
    pub sequence: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binary {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    Concat,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

impl Binary {
    pub fn priority(self) -> (u8, u8) {
        match self {
            Self::Add | Self::Sub => (6, 6),
            Self::Mul | Self::Div | Self::Mod => (7, 7),
            Self::Pow => (10, 9),
            Self::Concat => (5, 4),
            Self::Eq | Self::Ne | Self::Lt | Self::Le | Self::Gt | Self::Ge => (3, 3),
            Self::And => (2, 2),
            Self::Or => (1, 1),
        }
    }
    pub fn text(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Div => "/",
            Self::Mod => "%",
            Self::Pow => "^",
            Self::Concat => "..",
            Self::Eq => "==",
            Self::Ne => "~=",
            Self::Lt => "<",
            Self::Le => "<=",
            Self::Gt => ">",
            Self::Ge => ">=",
            Self::And => "and",
            Self::Or => "or",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unary {
    Neg,
    Not,
    Len,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Statement {
    Local {
        variables: Vec<VariableId>,
        values: Vec<Expr>,
    },
    Assign {
        targets: Vec<Expr>,
        values: Vec<Expr>,
    },
    Call(Expr),
    Return(Vec<Expr>),
    Break,
    Do(Block),
    If {
        condition: Expr,
        then_body: Block,
        else_body: Option<Block>,
    },
    While {
        condition: Expr,
        body: Block,
    },
    Repeat {
        body: Block,
        condition: Expr,
    },
    NumericFor {
        variable: VariableId,
        initial: Expr,
        limit: Expr,
        step: Option<Expr>,
        body: Block,
    },
    GenericFor {
        variables: Vec<VariableId>,
        values: Vec<Expr>,
        body: Block,
    },
    Function {
        target: Expr,
        method: bool,
        function: Function,
    },
    LocalFunction {
        variable: VariableId,
        function: Function,
    },
    Comment(String),
}
