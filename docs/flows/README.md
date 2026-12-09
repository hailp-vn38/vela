# Flow index

Task nền hiện tại dùng [ADR 0127](../adr/0127-orchestrator-flow-task-and-wiki-runtime.md), [Flow 16](16-task-flow-multi-kind-artifacts.md) và [Web Timeline](09-agent-job-web-timeline.md). Các flow của runtime Plugin/Job V3 và Knowledge V3 cũ (11, 12, 13, 15) đã chuyển vào [archive](../archive/README.md). Flow 08 Hybrid và Flow 10 OpenCode đã được loại bỏ.

1. [WebSocket](01-websocket.md)
2. [VAD](02-vad.md)
3. [ASR](03-asr.md)
4. [LLM](04-llm.md)
5. [TTS](05-tts.md)
6. [Interrupt / cancellation](06-interrupt-cancellation.md)
7. [Device MCP](07-device-mcp.md)
9. [Background Task — Web Timeline](09-agent-job-web-timeline.md)
14. [Knowledge Graph View, Wiki Chat và link Obsidian](14-knowledge-graph-v3.md)
16. [Unified Task Flow (`orchestrator_flow_rs`) & Multi-Kind Task Artifacts](16-task-flow-multi-kind-artifacts.md)
17. [Thu thập nhiều nguồn và nạp vào Wiki](17-batch-source-collection.md)
18. [Tin tức (News)](18-news.md)

Mỗi flow mô tả boundary, sequence, invariants và test contract. Khi hành vi runtime thay đổi, tài liệu flow tương ứng phải được cập nhật cùng PR. Hướng dẫn theo tính năng: [guides](../guides/).
