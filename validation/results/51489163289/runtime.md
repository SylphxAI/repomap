Metric | Baseline | Candidate | Median paired QPS change
---|---:|---:|---:
local first CLI ms | 468.120 | 455.181 | 
local cached CLI median ms | 467.416 | 451.696 | 
local warm MCP median ms | 1.163 | 1.348 | 
mounted first CLI ms | 16.576 | 15.942 | 
mounted cached CLI median ms | 18.284 | 18.643 | 
mounted warm MCP median ms | 1.278 | 1.286 | 
fresh consumer median ms | 92.927 | 93.385 | 
64 independent mounted agents, total USS MiB | 889.957 | 906.359 | 
500k mixed MCP median ms | 3.776 | 4.242 | 
500k mixed MCP max ms | 4.473 | 7.927 | 
rust-analyzer shared QPS | 1411.104 | 1399.313 | -1.43%
rust-analyzer shared p95 ms | 7.427 | 7.485 | 
rust-analyzer independent QPS | 1106.387 | 1062.508 | -3.97%
rust-analyzer independent p95 ms | 13.833 | 14.853 | 
django shared QPS | 1813.682 | 1825.516 | +0.21%
django shared p95 ms | 5.999 | 5.932 | 
django independent QPS | 1347.467 | 1349.601 | +0.36%
django independent p95 ms | 11.552 | 12.031 | 
