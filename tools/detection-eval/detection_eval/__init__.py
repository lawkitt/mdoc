"""The detection-options evaluation harness (lawkitt/mdoc#903); see README.md."""

import os

# ONNX Runtime's telemetry, off before any module here imports it (#1974).
# The pinned 1.27.0 has no uploader, but on Windows it writes trace events for
# the system whatever is set here: run these tools on macOS or Linux.
os.environ.update(ORT_DISABLE_TELEMETRY="1", ORT_RUNNING_UNIT_TESTS="1")
