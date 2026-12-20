# flare-top

flare-top is a full-screen terminal monitor for one Flare LLM inference server and the NVIDIA GPUs on the same Linux machine (x86_64 and aarch64).

It reads Flare's Prometheus metrics over HTTP and the GPUs through NVML, and shows them on three pages:

- **Overview**: prefill and generation throughput, speculative decoding, a GPU summary, and Flare's request, token and cache totals.
- **GPU**: utilisation, memory, power and temperature for each GPU, with clocks, PCIe link and throughput, throttle reasons and the processes using it.
- **Server**: request slots and queues, latency percentiles, engine time, the KV cache, the prefix and host caches, offload, and the Flare process.
