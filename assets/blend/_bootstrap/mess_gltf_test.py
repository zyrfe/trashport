# glTF export smoke test for the "mess" batch prop and structure .blend files.
# Runs props_gltf_test.py unchanged against this batch's asset table. Exports to
# a folder OUTSIDE the repo (never assets/models); read-only for the .blend files.
#
# Run: Blender -b --python assets/blend/_bootstrap/mess_gltf_test.py -- OUTDIR [id ...]
# (the scuttler is a character: test it with characters_check.py -- scuttler)

import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import props_check  # noqa: E402
from mess_check import MESS_ASSETS  # noqa: E402

props_check.ASSETS.clear()
props_check.ASSETS.update(MESS_ASSETS)
import props_gltf_test  # noqa: E402,F401  (runs on import)
