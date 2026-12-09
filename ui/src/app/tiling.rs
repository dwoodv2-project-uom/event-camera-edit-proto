use std::{cell::RefCell, rc::{Rc, Weak}};


/// Binary tree encoding tiling, each leaf is a window with an unique window id, and each inner node is a split.
/// This doesn't store visualisation state, just the tree structure.

#[derive(Debug, Clone, PartialEq)]
pub struct TileTree {
    nodes: Vec<Node>,
    window_count: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Split {
    pub split: SplitType,
    pub first: usize,
    pub second: usize,
}

#[derive(Debug, Clone, PartialEq)]
enum Node {
    Split(Split),
    Window(usize)
}

#[derive(Debug, Clone, PartialEq)]
pub enum SplitType {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SplitOrder {
    First,
    Second,
}

impl TileTree {
    pub fn new() -> Self {
        Self {
            nodes: vec![Node::Window(1)],
            window_count: 1,
        }
    }

    fn push_node(&mut self, node: Node) -> usize {
        if let Node::Window(_) = node {
            self.window_count += 1;
        }
        self.nodes.push(node);
        self.nodes.len() - 1
    }

    fn remove_node(&mut self, node: Node) -> Node {
        let node_idx = self.nodes.iter().position(|n| {
            matches!(n, n if *n == node)
        }).unwrap();

        if let Node::Window(_) = node {
            self.window_count -= 1;
        }

        self.nodes.remove(node_idx)
    }

    /// Splits a window into two windows, returning the new window ids.
    /// new_split_pos specifies the insertion order of the new window (i.e. for drag-and-drop), defaults to `SplitOrder::Second`.
    pub fn split(&mut self, window_id: usize, split: SplitType, new_split_pos: Option<SplitOrder>) -> (usize, usize) {
        /*
         * Turn a window to split into a split node, referencing the old window and the new window
         *
         * E.g. horizontal split b:
         *      Sv     Sv
         *      /\  => /\
         *     a  b   a Sh
         *              /\
         *             b  c
         *
         * This looks like:
         *+--------------------------+     +--------------------------+
         *|            |             |     |              |     2     |
         *|     1      |       2     | =>  |      1       +-----------+
         *|            |             |     |              |     3     |
         *+--------------------------+     +--------------------------+
         *
         */
        let window_idx = self.nodes.iter().position(|n| {
            matches!(n, Node::Window(id) if *id == window_id)
        }).unwrap();

        let window_node = self.nodes.get_mut(window_idx).unwrap();

        let window_id = match window_node {
            Node::Window(id) => *id,
            Node::Split(_) => unreachable!(),
        };

        match window_node {
            Node::Window(_) => {
                let new_window_id = self.window_count + 1;
                let window_idx = self.push_node(Node::Window(window_id));
                let new_window_idx = self.push_node(Node::Window(new_window_id));
                let (first, second, rtn_value) = match new_split_pos.unwrap_or(SplitOrder::Second) {
                    // e.g. old window left/up, new window right/down
                    SplitOrder::Second => (window_idx, new_window_idx, (window_id, new_window_id)),
                    // e.g. old window right/down, new window left/up
                    SplitOrder::First => (new_window_idx, window_idx, (new_window_id, window_id)),
                };
                self.nodes[window_idx] = Node::Split(Split { first: first, second: second, split: split });
                rtn_value
            }
            Node::Split(_) => unreachable!()
        }
    }

    pub fn close(&mut self, window_id: usize) {
        /*
         * Turn split node back into a window (replace split pointing to window with window node)
         *
         * E.g. close 3
         *    Sv      Sv
         *    /\  =>  /\
         *   1 Sh    1  2
         *     /\
         *    2  3
         *
         * This looks like:
         *+--------------------------+     +--------------------------+
         *|            |      2      |     |              |           |
         *|     1      +-------------+ =>  |      1       |    2      |
         *|            |      3      |     |              |           |
         *+--------------------------+     +--------------------------+
         *
         */
        let split_referencing_window = self.nodes.iter_mut().position(|n| {
            matches!(n, Node::Split(split) if split.first == window_id || split.second == window_id)
        }).unwrap();

        let window_to_close_id = if let Node::Split(split) = &self.nodes[split_referencing_window] {
            if split.first == window_id { split.second } else { split.first }
        } else {
            unreachable!();
        };

        let split = self.nodes.get_mut(split_referencing_window).unwrap();
        let remaining_window_idx = if let Node::Split(split) = split {
            if split.first == window_id { split.second } else { split.first }
        } else {
            unreachable!();
        };

        self.nodes[split_referencing_window] = Node::Window(remaining_window_idx);
        self.window_count -= 1;
        self.remove_node(Node::Window(window_to_close_id));

    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tiling() {
        let mut tree = TileTree::new();

        assert_eq!(tree.window_count, 1);
        /*
         * +--------------------------+
         * |            |       b     |
         * |    a       |-------------+
         * |            |  c   |  d   |
         * +--------------------------+
         */

        let (a, b) = tree.split(1, SplitType::Horizontal, None);
        println!("a_id: {}, b_id: {}", a, b);
        println!("tree after spliting a (id: 1) horizontally: {:?}", tree);
        assert_eq!(tree.window_count, 2);

        let (b, c) = tree.split(b, SplitType::Vertical, None);
        println!("tree after spliting b (id: {}) vertically: {:?}", b, tree);
        assert_eq!(tree.window_count, 3);

        let (c, d) = tree.split(c, SplitType::Vertical, Some(SplitOrder::First));
        println!("tree after spliting c (id: {}) vertically: {:?}", c, tree);
        assert_eq!(tree.window_count, 4);

        tree.close(d);
        println!("tree after removing d (id: {}): {:?}", d, tree);
        println!("{:?}", tree);

        assert_eq!(tree.window_count, 3);
    }
}
