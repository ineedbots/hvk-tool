//! Source AST with stable local identities shared by nested functions.
/// Index into the program-wide variable table, shared by nested functions.
pub type VariableId = usize;
/// Ordered statements in a lexical scope.
pub type Block = Vec<Statement>;

/// A recovered local identity and its chosen source name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variable {
    /// Valid Lua identifier selected for this local.
    pub name: String,
    /// Register associated with the recovered declaration.
    pub register: u16,
    /// Whether renaming must preserve this spelling, for example implicit `self`.
    pub fixed: bool,
}

/// Recovered source and its shared variable identities.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// Shared variable table indexed by VariableId throughout the program.
    pub variables: Vec<Variable>,
    /// Top-level recovered function.
    pub main: Function,
}

/// A recovered function body with parameter identities and vararg status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    /// Function identity used by recovery.
    pub id: usize,
    /// Fixed parameters in declaration order.
    pub parameters: Vec<VariableId>,
    /// Whether the function accepts variable arguments.
    pub vararg: bool,
    /// Statements executed by this function.
    pub body: Block,
}

/// A source expression preserving grouping, float32 bits and variable identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expr {
    Nil,
    Bool(bool),
    Number(u32),
    /// Target-width address literal with an `hi` suffix.
    LightUserData(u64),
    /// Aligned 64-bit integer literal with an `hl` suffix.
    Ui64(u64),
    /// Exact T8 hash value; its original string preimage is not required.
    XHash(u64),
    /// A verified T8 hash preimage with a function-name-compatible case spelling.
    HashName(Vec<u8>),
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

/// One constructor item with its source ordering metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableItem {
    /// Explicit record/index key, or None for a list item.
    pub key: Option<Expr>,
    /// Expression producing this constructor item.
    pub value: Expr,
    /// Constructor item ordering metadata retained by recovery.
    pub sequence: usize,
}

/// Lua binary operator with writer-specific binding powers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binary {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    ShiftLeft,
    ShiftRight,
    BitwiseAnd,
    BitwiseOr,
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
    /// Return left/right binding powers used to preserve Lua associativity.
    pub fn priority(self) -> (u8, u8) {
        match self {
            Self::Add | Self::Sub => (6, 6),
            Self::Mul | Self::Div | Self::Mod => (7, 7),
            Self::Pow => (10, 9),
            Self::Concat => (5, 4),
            Self::ShiftLeft | Self::ShiftRight => (5, 5),
            Self::BitwiseAnd | Self::BitwiseOr => (4, 4),
            Self::Eq | Self::Ne | Self::Lt | Self::Le | Self::Gt | Self::Ge => (3, 3),
            Self::And => (2, 2),
            Self::Or => (1, 1),
        }
    }
    /// Return the Lua source spelling of this operator.
    pub fn text(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Div => "/",
            Self::Mod => "%",
            Self::Pow => "^",
            Self::ShiftLeft => "<<",
            Self::ShiftRight => ">>",
            Self::BitwiseAnd => "&",
            Self::BitwiseOr => "|",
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

/// Lua unary negation, logical-not or length operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unary {
    Neg,
    Not,
    Len,
}

/// A recovered source statement, including explicit lexical scopes.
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
