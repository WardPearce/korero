//! The rail's server order (`server-order.ts`). It's a device preference, so the list of
//! servers keeps its own order (and its indexes) and only the rail sorts by this one.

use korero_client::Origin;

use crate::app::KoreroApp;

/// Indexes into `origins` in display order: positions in `order` first, then unlisted servers
/// in their given order (`sortByServerOrder`).
pub fn sorted<'a>(origins: impl IntoIterator<Item = &'a Origin>, order: &[Origin]) -> Vec<usize> {
    let origins: Vec<_> = origins.into_iter().collect();
    let mut indexes: Vec<usize> = (0..origins.len()).collect();
    let position = |origin: &Origin| order.iter().position(|o| o == origin).unwrap_or(order.len());
    // A stable sort keeps unlisted servers in their given order.
    indexes.sort_by_key(|&index| position(origins[index]));
    indexes
}

/// Moves `source` next to `target`, or `None` when that changes nothing (`moveServer`).
pub fn moved(origins: &[Origin], source: &Origin, target: &Origin, after: bool) -> Option<Vec<Origin>> {
    if source == target || !origins.contains(source) || !origins.contains(target) {
        return None;
    }
    let mut next: Vec<Origin> = origins.iter().filter(|origin| *origin != source).cloned().collect();
    let at = next.iter().position(|origin| origin == target)? + usize::from(after);
    next.insert(at, source.clone());
    (next != origins).then_some(next)
}

impl KoreroApp {
    /// Server indexes in the order the rail shows them.
    pub fn rail_order(&self) -> Vec<usize> {
        match &self.live {
            None => (0..crate::data::SERVERS.len()).collect(),
            Some(live) => sorted(live.servers.iter().map(|server| &server.saved.origin), &live.profile.server_order),
        }
    }

    /// Moves the server at `source` before or after the one at `target` and saves the order.
    pub fn reorder_server(&mut self, source: usize, target: usize, after: bool, cx: &mut gpui::Context<Self>) {
        let order = self.rail_order();
        let Some(live) = self.live.as_mut() else { return };
        let origins: Vec<Origin> = order.iter().filter_map(|&index| live.servers.get(index)).map(|server| server.saved.origin.clone()).collect();
        let (Some(source), Some(target)) = (live.servers.get(source), live.servers.get(target)) else { return };
        let Some(next) = moved(&origins, &source.saved.origin, &target.saved.origin, after) else { return };
        live.profile.server_order = next;
        if let Err(error) = live.store.save_profile(&live.profile) {
            live.notice = Some(error);
        }
        cx.notify();
    }

    /// Swaps the server at `index` with its neighbour in the rail.
    pub fn nudge_server(&mut self, index: usize, down: bool, cx: &mut gpui::Context<Self>) {
        let order = self.rail_order();
        let Some(position) = order.iter().position(|&i| i == index) else { return };
        let neighbour = if down { order.get(position + 1) } else { position.checked_sub(1).and_then(|p| order.get(p)) };
        if let Some(&neighbour) = neighbour {
            self.reorder_server(index, neighbour, down, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origins(names: &[&str]) -> Vec<Origin> {
        names.iter().map(|name| Origin::try_from(format!("https://{name}.example")).unwrap()).collect()
    }

    #[test]
    fn sorts_listed_servers_first_and_keeps_the_rest_in_order() {
        let all = origins(&["a", "b", "c", "d"]);
        let order = origins(&["c", "a"]);
        assert_eq!(sorted(&all, &order), vec![2, 0, 1, 3]);
        assert_eq!(sorted(&all, &[]), vec![0, 1, 2, 3]);
    }

    #[test]
    fn moves_next_to_the_target() {
        let all = origins(&["a", "b", "c"]);
        assert_eq!(moved(&all, &all[0], &all[2], true), Some(origins(&["b", "c", "a"])));
        assert_eq!(moved(&all, &all[2], &all[0], false), Some(origins(&["c", "a", "b"])));
        assert_eq!(moved(&all, &all[0], &all[1], false), None, "already before its target");
        assert_eq!(moved(&all, &all[0], &all[0], true), None);
        assert_eq!(moved(&all, &origins(&["z"])[0], &all[0], true), None);
    }
}
