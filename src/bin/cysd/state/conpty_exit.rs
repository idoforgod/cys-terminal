//! Windows ConPTY lifetime. The deterministic decision is also exercised on Unix hosts.
fn proved_empty(active: Option<u32>) -> bool {
    active == Some(0)
}

trait Provider {
    fn wait_for_root(&mut self) -> bool;
    fn fence(&mut self);
    fn release(&mut self) -> bool;
    fn drained(&mut self) -> bool;
    fn tree_empty(&mut self) -> bool;
    fn close(&mut self);
}

fn drive(provider: &mut impl Provider) {
    if !provider.wait_for_root() {
        return;
    }
    provider.fence();
    // Release permits drain without disturbing other attached clients. Older
    // providers need close to generate the terminal read in the first place.
    if (provider.release() && provider.drained()) || provider.tree_empty() {
        provider.close();
    }
}

#[cfg(windows)]
pub(super) mod native;

#[cfg(test)]
mod tests;
