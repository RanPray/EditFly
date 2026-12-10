# On-device AI models

| File | Model | Source | License |
|------|-------|--------|---------|
| `face_yunet.onnx` | YuNet face detector (2023mar), 640x640 input | [OpenCV Zoo](https://github.com/opencv/opencv_zoo/tree/main/models/face_detection_yunet) | MIT |
| `person_pphumanseg.onnx` | PP-HumanSeg portrait segmentation (2023mar), 192x192 input | [OpenCV Zoo](https://github.com/opencv/opencv_zoo/tree/main/models/human_segmentation_pphumanseg), from PaddleSeg | Apache-2.0 |
| `upscale_quicksrnet_x4.onnx` | QuickSRNetSmall super resolution, 4x, 128x128 tiles (weights merged into one file) | [Qualcomm AI Hub](https://huggingface.co/qualcomm/QuickSRNetSmall) | BSD-3-Clause |

All run on the CPU with [tract](https://github.com/sonos/tract), fully offline.
