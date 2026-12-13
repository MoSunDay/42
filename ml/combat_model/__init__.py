"""XianArena Specialized 10v10 Combat Neural Architecture (`ml/combat_model`).

Implements the Entity-Skill Cross-Attention Transformer, 10-unit speed-ordered
autoregressive pointer joint-action policy, asymmetric CTDE Critic (Omniscient + Partial),
and auxiliary mechanics comprehension head.

Provides both:
- `torch_model.EntitySkillCombatNet`: Canonical PyTorch `nn.Module` for RTX 4060 Ti+ GPU training
- `numpy_model.NumpyCombatModel`: 100% pure-NumPy vectorized forward/backward/AdamW engine
  sharing identical parameter names & `XAMODEL1` / ONNX weight formats for offline CPU execution.
"""

from .config import CombatModelConfig
from .numpy_model import NumpyCombatModel, AdamWOptimizer
from .weights_io import (
    XAMODEL_MAGIC,
    export_minimal_onnx,
    load_xamodel,
    save_xamodel,
    verify_minimal_onnx,
)

__all__ = [
    "CombatModelConfig",
    "NumpyCombatModel",
    "AdamWOptimizer",
    "XAMODEL_MAGIC",
    "save_xamodel",
    "load_xamodel",
    "export_minimal_onnx",
    "verify_minimal_onnx",
]
