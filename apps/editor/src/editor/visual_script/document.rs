use std::collections::BTreeMap;

use egui_snarl::{InPinId, NodeId, OutPinId, Snarl};
use serde_json::{Value, json};

use super::NodeData;
use super::model::{GraphContext, NodeKind, VisualNode, pin_layout};
/// Documento canónico `VisualGraphDocument` (idéntico al formato React).
#[derive(Debug, Clone)]
pub(crate) struct GraphDocument {
    pub(crate) context: GraphContext,
    pub(crate) scene_id: Option<u64>,
    pub(crate) entity_id: Option<u64>,
    pub(crate) graph: Snarl<VisualNode>,
}

impl GraphDocument {
    pub(crate) fn empty(
        context: GraphContext,
        scene_id: Option<u64>,
        entity_id: Option<u64>,
    ) -> Self {
        Self {
            context,
            scene_id,
            entity_id,
            graph: Snarl::new(),
        }
    }

    /// Serializa al mismo JSON que `flowToGraph` producía en React.
    pub(crate) fn to_json(&self) -> Value {
        let nodes: Vec<Value> = self
            .graph
            .nodes_pos_ids()
            .map(|(_, pos, node)| {
                json!({
                    "id": node.uid,
                    "type": node.kind.as_str(),
                    "position": { "x": pos.x, "y": pos.y },
                    "data": node.data.to_value(node.kind),
                })
            })
            .collect();
        let uid_by_node: BTreeMap<NodeId, String> = self
            .graph
            .node_ids()
            .map(|(id, node)| (id, node.uid.clone()))
            .collect();
        let edges: Vec<Value> = self
            .graph
            .wires()
            .filter_map(|(from, to)| {
                let source = uid_by_node.get(&from.node)?;
                let target = uid_by_node.get(&to.node)?;
                let (_, outputs) = pin_layout(self.graph[from.node].kind);
                let (inputs, _) = pin_layout(self.graph[to.node].kind);
                let source_handle = outputs.get(from.output)?.handle();
                let target_handle = inputs.get(to.input)?.handle();
                Some(json!({
                    "id": format!("e_{}_{}_{}_{}", source, source_handle, target, target_handle),
                    "source": source,
                    "sourceHandle": source_handle,
                    "target": target,
                    "targetHandle": target_handle,
                }))
            })
            .collect();
        let mut out = json!({
            "version": 1,
            "context": self.context.as_str(),
            "nodes": nodes,
            "edges": edges,
        });
        if let Some(id) = self.scene_id {
            out["sceneId"] = json!(id);
        }
        if let Some(id) = self.entity_id {
            out["entityId"] = json!(id);
        }
        out
    }

    /// Lee el grafo canónico guardado (o construye el grafo vacío).
    pub(crate) fn from_json(
        value: Option<&Value>,
        context: GraphContext,
        scene_id: Option<u64>,
        entity_id: Option<u64>,
    ) -> Self {
        let mut doc = Self::empty(context, scene_id, entity_id);
        let Some(value) = value else {
            return doc;
        };
        let Some(nodes) = value.get("nodes").and_then(Value::as_array) else {
            return doc;
        };

        let mut node_by_uid = BTreeMap::new();
        let mut pending_edges = Vec::new();
        for node in nodes {
            let Some(uid) = node.get("id").and_then(Value::as_str) else {
                continue;
            };
            let Some(kind) = node
                .get("type")
                .and_then(Value::as_str)
                .and_then(NodeKind::parse)
            else {
                continue;
            };
            let x = node
                .get("position")
                .and_then(|p| p.get("x"))
                .and_then(Value::as_f64)
                .unwrap_or(80.0) as f32;
            let y = node
                .get("position")
                .and_then(|p| p.get("y"))
                .and_then(Value::as_f64)
                .unwrap_or(80.0) as f32;
            let data = NodeData::from_value(kind, node.get("data"));
            let snarl_id = doc.graph.insert_node(
                egui::pos2(x, y),
                VisualNode::new(kind, uid.to_string(), data),
            );
            node_by_uid.insert(uid.to_string(), snarl_id);
        }

        if let Some(edges) = value.get("edges").and_then(Value::as_array) {
            for edge in edges {
                let (Some(source), Some(target)) = (
                    edge.get("source").and_then(Value::as_str),
                    edge.get("target").and_then(Value::as_str),
                ) else {
                    continue;
                };
                pending_edges.push((
                    source.to_string(),
                    edge.get("sourceHandle")
                        .and_then(Value::as_str)
                        .unwrap_or("exec")
                        .to_string(),
                    target.to_string(),
                    edge.get("targetHandle")
                        .and_then(Value::as_str)
                        .unwrap_or("exec_in")
                        .to_string(),
                ));
            }
        }

        for (source, source_handle, target, target_handle) in pending_edges {
            let (Some(&from), Some(&to)) = (node_by_uid.get(&source), node_by_uid.get(&target))
            else {
                continue;
            };
            let (_, outputs) = pin_layout(doc.graph[from].kind);
            let (inputs, _) = pin_layout(doc.graph[to].kind);
            let Some(output) = outputs.iter().position(|pin| pin.handle() == source_handle) else {
                continue;
            };
            let Some(input) = inputs.iter().position(|pin| pin.handle() == target_handle) else {
                continue;
            };
            doc.graph
                .connect(OutPinId { node: from, output }, InPinId { node: to, input });
        }
        doc
    }

    /// Busca un nodo por su id canónico.
    pub(crate) fn node_by_uid(&self, uid: &str) -> Option<NodeId> {
        self.graph
            .node_ids()
            .find(|(_, node)| node.uid == uid)
            .map(|(id, _)| id)
    }
}

/// Marca de tiempo barata para ids únicos (sin añadir dependencias).
pub(crate) fn chrono_stamp() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default()
}
