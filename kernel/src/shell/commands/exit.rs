use crate::shell::command::CommandResult;

pub fn execute(args: &[&str]) -> CommandResult {
    if !args.is_empty() {
        crate::println!("Usage: exit");
        return CommandResult::Continue;
    }

    CommandResult::PowerOffRequested
}   