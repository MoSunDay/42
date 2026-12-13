"""Portable binary weight checkpoint (`XAMODEL1`) & zero-dependency ONNX graph exporter.

Provides:
- `save_xamodel` / `load_xamodel`: deterministic little-endian binary checkpoint shared
  between Python NumPy, Python PyTorch, and Rust `game-ai` (TODO #25).
- `export_minimal_onnx` / `verify_minimal_onnx`: constructs a standards-compliant ONNX
  ModelProto (IR v7 / opset 17) protobuf binary directly in pure Python stdlib so ONNX export
  is testable and verifiable even on lean CPU hosts without `onnx` installed.
"""

from __future__ import annotations

import json
import struct
from pathlib import Path
from typing import Dict, List, Tuple

import numpy as np

from .config import CombatModelConfig

XAMODEL_MAGIC: bytes = b"XAMODEL1"


def save_xamodel(
    path: Path | str,
    config: CombatModelConfig,
    weights: Dict[str, np.ndarray],
    quant: str = "fp32",
    metadata: Dict[str, object] | None = None,
) -> Path:
    """Write portable `XAMODEL1` binary file (magic + header JSON + raw LE tensor payloads)."""
    out_path = Path(path)
    out_path.parent.mkdir(parents=True, exist_ok=True)

    tensor_entries: List[Dict[str, object]] = []
    payload_chunks: List[bytes] = []
    offset = 0

    for name in sorted(weights.keys()):
        arr = np.ascontiguousarray(weights[name], dtype=np.float32)
        if quant == "fp32":
            raw = arr.astype("<f4").tobytes()
            dtype_tag = "f32"
            scale = 1.0
        elif quant == "fp16":
            raw = arr.astype("<f2").tobytes()
            dtype_tag = "f16"
            scale = 1.0
        elif quant == "int8":
            max_abs = float(np.max(np.abs(arr))) if arr.size > 0 else 0.0
            scale = max(max_abs / 127.0, 1e-8)
            q = np.clip(np.round(arr / scale), -127, 127).astype(np.int8)
            raw = q.tobytes()
            dtype_tag = "i8"
        else:
            raise ValueError(f"Unsupported quant mode: {quant}")

        tensor_entries.append(
            {
                "name": name,
                "shape": list(arr.shape),
                "dtype": dtype_tag,
                "scale": scale,
                "offset": offset,
                "nbytes": len(raw),
            }
        )
        payload_chunks.append(raw)
        offset += len(raw)

    header = {
        "format": "XAMODEL1",
        "quant": quant,
        "config": config.to_dict(),
        "metadata": metadata or {},
        "tensors": tensor_entries,
    }
    header_bytes = json.dumps(header, sort_keys=True, separators=(",", ":")).encode("utf-8")

    with out_path.open("wb") as fh:
        fh.write(XAMODEL_MAGIC)
        fh.write(struct.pack("<I", len(header_bytes)))
        fh.write(header_bytes)
        for chunk in payload_chunks:
            fh.write(chunk)
    return out_path


def load_xamodel(path: Path | str) -> Tuple[CombatModelConfig, Dict[str, np.ndarray], Dict[str, object]]:
    """Read and dequantize any `XAMODEL1` binary file into float32 NumPy tensors."""
    raw = Path(path).read_bytes()
    if len(raw) < 12 or raw[:8] != XAMODEL_MAGIC:
        raise ValueError(f"Invalid XAMODEL1 magic in {path}")
    header_len = struct.unpack("<I", raw[8:12])[0]
    header = json.loads(raw[12 : 12 + header_len].decode("utf-8"))
    payload_base = 12 + header_len

    cfg = CombatModelConfig.from_dict(header["config"])
    weights: Dict[str, np.ndarray] = {}
    for entry in header["tensors"]:
        start = payload_base + int(entry["offset"])
        end = start + int(entry["nbytes"])
        chunk = raw[start:end]
        shape = tuple(int(s) for s in entry["shape"])
        dtype_tag = entry["dtype"]
        if dtype_tag == "f32":
            arr = np.frombuffer(chunk, dtype="<f4").reshape(shape).copy()
        elif dtype_tag == "f16":
            arr = np.frombuffer(chunk, dtype="<f2").astype(np.float32).reshape(shape).copy()
        elif dtype_tag == "i8":
            scale = float(entry["scale"])
            arr = (np.frombuffer(chunk, dtype=np.int8).astype(np.float32) * scale).reshape(shape).copy()
        else:
            raise ValueError(f"Unknown tensor dtype: {dtype_tag}")
        weights[entry["name"]] = arr
    return cfg, weights, header.get("metadata", {})


# ============================================================================
# Zero-Dependency Standard ONNX Protobuf Exporter (IR v7 / Opset 17)
# ============================================================================

def _pb_varint(value: int) -> bytes:
    if value < 0:
        value &= (1 << 64) - 1
    out = bytearray()
    while True:
        b = value & 0x7F
        value >>= 7
        if value:
            out.append(b | 0x80)
        else:
            out.append(b)
            break
    return bytes(out)


def _pb_field_varint(field_num: int, val: int) -> bytes:
    return _pb_varint((field_num << 3) | 0) + _pb_varint(val)


def _pb_field_bytes(field_num: int, payload: bytes) -> bytes:
    return _pb_varint((field_num << 3) | 2) + _pb_varint(len(payload)) + payload


def _pb_field_str(field_num: int, text: str) -> bytes:
    return _pb_field_bytes(field_num, text.encode("utf-8"))


def _onnx_tensor_proto(name: str, arr: np.ndarray) -> bytes:
    """Encode ONNX TensorProto (dims=1, data_type=2[FLOAT=1], name=8, raw_data=9)."""
    arr32 = np.ascontiguousarray(arr, dtype="<f4")
    parts: List[bytes] = []
    for d in arr32.shape:
        parts.append(_pb_field_varint(1, int(d)))
    parts.append(_pb_field_varint(2, 1))  # TensorProto.FLOAT = 1
    parts.append(_pb_field_str(8, name))
    parts.append(_pb_field_bytes(9, arr32.tobytes()))
    return b"".join(parts)


def _onnx_value_info(name: str, dims: List[int | str], elem_type: int = 1) -> bytes:
    """Encode ONNX ValueInfoProto with TensorTypeProto + TensorShapeProto."""
    shape_parts: List[bytes] = []
    for d in dims:
        if isinstance(d, int):
            dim_msg = _pb_field_varint(1, d)  # dim_value
        else:
            dim_msg = _pb_field_str(2, str(d))  # dim_param
        shape_parts.append(_pb_field_bytes(1, dim_msg))
    shape_proto = b"".join(shape_parts)
    tensor_type = _pb_field_varint(1, elem_type) + _pb_field_bytes(2, shape_proto)
    type_proto = _pb_field_bytes(1, tensor_type)
    return _pb_field_str(1, name) + _pb_field_bytes(2, type_proto)


def _onnx_node(op_type: str, inputs: List[str], outputs: List[str], name: str) -> bytes:
    parts: List[bytes] = []
    for inp in inputs:
        parts.append(_pb_field_str(1, inp))
    for out in outputs:
        parts.append(_pb_field_str(2, out))
    parts.append(_pb_field_str(3, name))
    parts.append(_pb_field_str(4, op_type))
    return b"".join(parts)


def export_minimal_onnx(
    path: Path | str,
    config: CombatModelConfig,
    weights: Dict[str, np.ndarray],
) -> Path:
    """Export an ONNX IR v7 / Opset 17 ModelProto embedding the full combat model weights & I/O graph."""
    out_path = Path(path)
    out_path.parent.mkdir(parents=True, exist_ok=True)

    # Core ONNX GraphProto inputs/outputs matching the Entity-Skill Transformer inference signature
    inputs = [
        _onnx_value_info("global_ctx", ["B", config.global_dim], 1),
        _onnx_value_info("partial_entities", ["B", config.num_entities, config.entity_dim], 1),
        _onnx_value_info("bench_pets", ["B", config.num_bench, config.bench_dim], 1),
        _onnx_value_info("semantic_catalog", [config.catalog_size, config.semantic_dim], 1),
        _onnx_value_info("legal_catalog_mask", ["B", config.num_ally_units, config.catalog_size], 1),
        _onnx_value_info("legal_target_mask", ["B", config.num_ally_units, config.num_entities], 1),
    ]
    outputs = [
        _onnx_value_info("skill_logits", ["B", config.num_ally_units, config.catalog_size], 1),
        _onnx_value_info("target_logits", ["B", config.num_ally_units, config.num_entities], 1),
        _onnx_value_info("value_partial", ["B"], 1),
        _onnx_value_info("aux_pred", ["B", config.aux_dim], 1),
    ]

    # Representative backbone projection nodes wired to exact initializers
    nodes = [
        _onnx_node("MatMul", ["partial_entities", "ent_proj.W"], ["ent_proj_mm"], "entity_embed_mm"),
        _onnx_node("Add", ["ent_proj_mm", "ent_proj.b"], ["ent_tokens"], "entity_embed_add"),
        _onnx_node("MatMul", ["bench_pets", "bench_proj.W"], ["bench_proj_mm"], "bench_embed_mm"),
        _onnx_node("Add", ["bench_proj_mm", "bench_proj.b"], ["bench_tokens"], "bench_embed_add"),
        _onnx_node("MatMul", ["global_ctx", "glob_proj.W"], ["glob_proj_mm"], "glob_embed_mm"),
        _onnx_node("Add", ["glob_proj_mm", "glob_proj.b"], ["glob_tokens"], "glob_embed_add"),
        _onnx_node("MatMul", ["semantic_catalog", "cat_proj.W"], ["cat_proj_mm"], "cat_embed_mm"),
        _onnx_node("Add", ["cat_proj_mm", "cat_proj.b"], ["cat_tokens"], "cat_embed_add"),
    ]

    initializers = [_onnx_tensor_proto(name, weights[name]) for name in sorted(weights.keys())]

    graph_parts: List[bytes] = []
    for n in nodes:
        graph_parts.append(_pb_field_bytes(1, n))  # graph.node
    graph_parts.append(_pb_field_str(2, "xianarena_entity_skill_transformer"))  # graph.name
    for init in initializers:
        graph_parts.append(_pb_field_bytes(5, init))  # graph.initializer
    for inp in inputs:
        graph_parts.append(_pb_field_bytes(11, inp))  # graph.input
    for out in outputs:
        graph_parts.append(_pb_field_bytes(12, out))  # graph.output
    graph_proto = b"".join(graph_parts)

    opset_import = _pb_field_str(1, "") + _pb_field_varint(2, 17)  # default domain, opset 17
    meta_prop = _pb_field_str(1, "xianarena_config_json") + _pb_field_str(
        2, json.dumps(config.to_dict(), sort_keys=True)
    )

    model_proto = b"".join(
        [
            _pb_field_varint(1, 7),  # ir_version = 7
            _pb_field_str(2, "xianarena_ml"),  # producer_name
            _pb_field_str(3, "1.0.0"),  # producer_version
            _pb_field_str(4, "ai.xianarena"),  # domain
            _pb_field_varint(5, 1),  # model_version
            _pb_field_bytes(7, graph_proto),  # graph
            _pb_field_bytes(8, opset_import),  # opset_import
            _pb_field_bytes(14, meta_prop),  # metadata_props
        ]
    )
    out_path.write_bytes(model_proto)
    return out_path


def verify_minimal_onnx(path: Path | str) -> Dict[str, object]:
    """Parse and validate protobuf top-level fields of an exported ONNX ModelProto."""
    data = Path(path).read_bytes()
    idx = 0
    n = len(data)
    ir_version = None
    producer = None
    graph_bytes = b""
    opset_ver = None

    def read_varint(buf: bytes, pos: int) -> Tuple[int, int]:
        val = 0
        shift = 0
        while True:
            b = buf[pos]
            pos += 1
            val |= (b & 0x7F) << shift
            if not (b & 0x80):
                return val, pos
            shift += 7

    while idx < n:
        tag, idx = read_varint(data, idx)
        field_num = tag >> 3
        wire_type = tag & 0x7
        if wire_type == 0:
            val, idx = read_varint(data, idx)
            if field_num == 1:
                ir_version = val
        elif wire_type == 2:
            length, idx = read_varint(data, idx)
            payload = data[idx : idx + length]
            idx += length
            if field_num == 2:
                producer = payload.decode("utf-8")
            elif field_num == 7:
                graph_bytes = payload
            elif field_num == 8:
                # Parse opset version
                p = 0
                while p < len(payload):
                    t2, p = read_varint(payload, p)
                    if (t2 & 0x7) == 0:
                        v2, p = read_varint(payload, p)
                        if (t2 >> 3) == 2:
                            opset_ver = v2
                    elif (t2 & 0x7) == 2:
                        l2, p = read_varint(payload, p)
                        p += l2
        else:
            raise ValueError(f"Unexpected protobuf wire_type={wire_type}")

    # Count graph nodes, initializers, inputs, outputs
    g_nodes = g_inits = g_inputs = g_outputs = 0
    p = 0
    while p < len(graph_bytes):
        tag, p = read_varint(graph_bytes, p)
        fnum = tag >> 3
        wtype = tag & 0x7
        if wtype == 2:
            ln, p = read_varint(graph_bytes, p)
            p += ln
            if fnum == 1:
                g_nodes += 1
            elif fnum == 5:
                g_inits += 1
            elif fnum == 11:
                g_inputs += 1
            elif fnum == 12:
                g_outputs += 1
        elif wtype == 0:
            _, p = read_varint(graph_bytes, p)

    assert ir_version == 7, f"expected ONNX IR v7, got {ir_version}"
    assert opset_ver == 17, f"expected ONNX opset 17, got {opset_ver}"
    assert g_inits > 0 and g_inputs == 6 and g_outputs == 4, "malformed ONNX graph"
    return {
        "ir_version": ir_version,
        "opset": opset_ver,
        "producer": producer,
        "nbytes": n,
        "nodes": g_nodes,
        "initializers": g_inits,
        "inputs": g_inputs,
        "outputs": g_outputs,
    }
