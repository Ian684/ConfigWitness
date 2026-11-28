use crate::{EvidenceKind, KeyId, SourceSpan};
use petgraph::{
    Direction,
    algo::kosaraju_scc,
    graph::{DiGraph, EdgeIndex, NodeIndex},
    visit::{EdgeFiltered, EdgeRef},
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DependencyKind {
    Defines,
    References,
    Overrides,
    FlowsTo,
    Consumes,
    Guards,
    DependsOn,
    Constraint,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkGuard {
    Always,
    TrueInModel,
    FalseInModel,
    Unknown,
}

/// Edges point from the dependency to its downstream consumer.
#[derive(Clone, Debug, Serialize)]
pub struct DependencyEdge {
    pub from: KeyId,
    pub to: KeyId,
    pub kind: DependencyKind,
    pub guard: LinkGuard,
    pub evidence: EvidenceKind,
    pub source: SourceSpan,
}

impl DependencyEdge {
    fn certain(&self) -> bool {
        matches!(self.guard, LinkGuard::Always | LinkGuard::TrueInModel)
            && !matches!(
                self.evidence,
                EvidenceKind::Heuristic | EvidenceKind::Unknown
            )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SliceDirection {
    Forward,
    Backward,
}

#[derive(Debug, Serialize)]
pub struct ImpactNode {
    pub key: KeyId,
    pub certain: bool,
    pub via: DependencyEdge,
}

#[derive(Debug, Serialize)]
pub struct ImpactSlice {
    pub root: KeyId,
    pub direction: SliceDirection,
    pub nodes: Vec<ImpactNode>,
}

impl ImpactSlice {
    pub fn path_to(&self, key: &KeyId) -> Option<Vec<&DependencyEdge>> {
        let mut current = key;
        let mut path = Vec::new();
        while *current != self.root && path.len() < self.nodes.len() {
            let index = self
                .nodes
                .binary_search_by(|node| node.key.cmp(current))
                .ok()?;
            let edge = &self.nodes[index].via;
            path.push(edge);
            current = match self.direction {
                SliceDirection::Forward => &edge.from,
                SliceDirection::Backward => &edge.to,
            };
        }
        if *current != self.root {
            return None;
        }
        path.reverse();
        Some(path)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GraphError {
    Limit,
    MissingRoot,
}

pub struct DependencyGraph {
    graph: DiGraph<KeyId, DependencyEdge>,
    indices: BTreeMap<KeyId, NodeIndex>,
}

impl DependencyGraph {
    /// Bound nodes and edges independently, even for repeated identical input.
    pub fn new(
        keys: impl IntoIterator<Item = KeyId>,
        edges: impl IntoIterator<Item = DependencyEdge>,
        max_items: usize,
    ) -> Result<Self, GraphError> {
        let limit = max_items.min(65536);
        let mut keys = keys.into_iter().take(limit + 1).collect::<Vec<_>>();
        let mut edges = edges.into_iter().take(limit + 1).collect::<Vec<_>>();
        if keys.len() > limit || edges.len() > limit {
            return Err(GraphError::Limit);
        }
        keys.extend(
            edges
                .iter()
                .flat_map(|edge| [edge.from.clone(), edge.to.clone()]),
        );
        let keys: BTreeSet<_> = keys.into_iter().collect();
        if keys.len() > limit {
            return Err(GraphError::Limit);
        }
        edges.sort_by(|left, right| {
            (
                &left.from,
                &left.to,
                left.kind,
                left.guard,
                &left.source.path,
                left.source.bytes().start,
            )
                .cmp(&(
                    &right.from,
                    &right.to,
                    right.kind,
                    right.guard,
                    &right.source.path,
                    right.source.bytes().start,
                ))
        });
        let mut graph = DiGraph::with_capacity(keys.len(), edges.len());
        let indices: BTreeMap<_, _> = keys
            .into_iter()
            .map(|key| (key.clone(), graph.add_node(key)))
            .collect();
        for edge in edges {
            graph.add_edge(indices[&edge.from], indices[&edge.to], edge);
        }
        Ok(Self { graph, indices })
    }

    pub fn slice(
        &self,
        root: &KeyId,
        direction: SliceDirection,
    ) -> Result<ImpactSlice, GraphError> {
        let start = *self.indices.get(root).ok_or(GraphError::MissingRoot)?;
        let direction_in_graph = match direction {
            SliceDirection::Forward => Direction::Outgoing,
            SliceDirection::Backward => Direction::Incoming,
        };
        // Prefer a certain path even if a shorter possible path reached the node first.
        let mut visits = vec![None; self.graph.node_count()];
        visits[start.index()] = Some((true, None::<EdgeIndex>));
        let mut queue = VecDeque::from([start]);
        while let Some(current) = queue.pop_front() {
            let certain = visits[current.index()].is_some_and(|(certain, _)| certain);
            for edge in self.graph.edges_directed(current, direction_in_graph) {
                if edge.weight().guard == LinkGuard::FalseInModel {
                    continue;
                }
                let next = match direction {
                    SliceDirection::Forward => edge.target(),
                    SliceDirection::Backward => edge.source(),
                };
                let next_certain = certain && edge.weight().certain();
                if visits[next.index()].is_none_or(|(was_certain, _)| next_certain && !was_certain)
                {
                    visits[next.index()] = Some((next_certain, Some(edge.id())));
                    queue.push_back(next);
                }
            }
        }
        let nodes = self
            .indices
            .iter()
            .filter_map(|(key, index)| {
                let (certain, via) = visits[index.index()]?;
                Some(ImpactNode {
                    key: key.clone(),
                    certain,
                    via: self.graph[via?].clone(),
                })
            })
            .collect();
        Ok(ImpactSlice {
            root: root.clone(),
            direction,
            nodes,
        })
    }

    /// SCCs include unresolved guards and exclude guards already false in the model.
    pub fn cycles(&self) -> Vec<Vec<KeyId>> {
        let open = EdgeFiltered::from_fn(&self.graph, |edge| {
            edge.weight().guard != LinkGuard::FalseInModel
        });
        let mut components: Vec<_> = kosaraju_scc(&open)
            .into_iter()
            .filter(|nodes| {
                nodes.len() > 1
                    || self.graph.edges(nodes[0]).any(|edge| {
                        edge.target() == nodes[0] && edge.weight().guard != LinkGuard::FalseInModel
                    })
            })
            .map(|nodes| {
                let mut keys: Vec<_> = nodes
                    .into_iter()
                    .map(|node| self.graph[node].clone())
                    .collect();
                keys.sort();
                keys
            })
            .collect();
        components.sort();
        components
    }
}
