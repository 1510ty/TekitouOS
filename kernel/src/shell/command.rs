use super::commands;
use super::parser::ParsedCommand;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandResult {
    Continue,
    PowerOffRequested,
}

#[derive(Clone, Copy)]
pub struct Command {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub description: &'static str,
    pub usage: &'static str,
    pub execute: fn(&[&str]) -> CommandResult,
}

/// 登録されているコマンド。
pub(super) static COMMANDS: &[Command] = &[
    Command {
        name: "help",
        aliases: &[],
        description: "存在するコマンドを表示します",
        usage: "help [コマンド]",
        execute: commands::help::execute,
    },
    Command {
        name: "exit",
        aliases: &[],
        description: "システムのシャットダウンリクエストを送信します",
        usage: "exit",
        execute: commands::exit::execute,
    },
    Command {
        name: "ls",
        aliases: &["dir"],
        description: "ディレクトリの中身を表示します",
        usage: "ls [path]",
        execute: commands::ls::execute,
    },
    Command {
        name: "sysinfo",
        aliases: &[],
        description: "システム情報を表示します",
        usage: "sysinfo",
        execute: commands::sysinfo::execute,
    },
];

pub(super) fn find_command(
    name: &str,
) -> Option<&'static Command> {
    COMMANDS.iter().find(|entry| {
        entry.name == name
            || entry.aliases.iter().any(|alias| *alias == name)
    })
}

/// 解析済みコマンドを実行する。
pub(super) fn dispatch(
    command: &ParsedCommand<'_>,
) -> CommandResult {
    let Some(entry) = find_command(command.name)
    else {
        crate::println!(
            "未知のコマンド: {}",
            command.name
        );

        crate::println!(
            "'help' と入力することで存在するコマンドを確認できます"
        );

        return CommandResult::Continue;
    };

    (entry.execute)(command.args())
}