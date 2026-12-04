const MAX_ARGS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    InvalidCommandName,
    TooManyArguments,
}

pub struct ParsedCommand<'a> {
    pub name: &'a str,

    args: [&'a str; MAX_ARGS],
    arg_count: usize,
}

impl<'a> ParsedCommand<'a> {
    pub fn args(&self) -> &[&'a str] {
        &self.args[..self.arg_count]
    }

    pub fn argc(&self) -> usize {
        self.arg_count
    }
}

/// コマンド文字列を解析する。
pub fn parse(
    input: &str,
) -> Result<Option<ParsedCommand<'_>>, ParseError> {
    let mut tokens = input.split_ascii_whitespace();

    let Some(name) = tokens.next() else {
        return Ok(None);
    };

    // コマンド名の検証
    if !name.bytes().all(|b| {
        b.is_ascii_lowercase()
            || b.is_ascii_digit()
            || b == b'_'
            || b == b'-'
    }) {
        return Err(ParseError::InvalidCommandName);
    }

    let mut args = [""; MAX_ARGS];
    let mut arg_count = 0;

    for token in tokens {
        if arg_count >= MAX_ARGS {
            return Err(ParseError::TooManyArguments);
        }

        args[arg_count] = token;
        arg_count += 1;
    }

    Ok(Some(ParsedCommand {
        name,
        args,
        arg_count,
    }))
}