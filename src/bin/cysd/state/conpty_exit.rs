//! Windows ConPTY lifetime. The deterministic decision is also exercised on Unix hosts.
trait Provider {
    fn wait_for_root(&mut self) -> bool;
    fn fence(&mut self);
    fn release(&mut self) -> bool;
    fn drained(&mut self) -> bool;
    fn tree_empty(&mut self) -> bool;
    fn close(&mut self);
}

fn drive(_provider: &mut impl Provider) {}

#[cfg(test)]
mod tests;
