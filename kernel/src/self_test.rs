
mod memory;
mod paging;
mod heap;

/// カーネルの起動時セルフテストを実行する。
pub fn run() {
    memory::run();
    paging::run();
    heap::run();
}
