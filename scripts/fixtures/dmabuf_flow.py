"""Linux DMA-BUF v4 protocol and software import flows."""

import os



def available():
    if os.access("/dev/udmabuf", os.R_OK | os.W_OK):
        return True

    print("SKIP dma-buf import: /dev/udmabuf unavailable", flush=True)

    return False


# Registered by session-smoke in this order.
FLOWS = (
    dmabuf_feedback,
    dmabuf_errors,
    dmabuf_pixels,
    dmabuf_direct,
    dmabuf_disconnect,
    dmabuf_fence,
)
