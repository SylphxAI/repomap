Metric | Baseline | Candidate | Median paired QPS change
---|---:|---:|---:
local first CLI ms | 565.339 | 550.064 | 
local cached CLI median ms | 560.444 | 547.353 | 
local warm MCP median ms | 1.434 | 1.354 | 
mounted first CLI ms | 19.115 | 17.359 | 
mounted cached CLI median ms | 20.537 | 18.843 | 
mounted warm MCP median ms | 1.506 | 1.464 | 
fresh consumer median ms | 130.296 | 123.624 | 
64 independent mounted agents, total USS MiB | 880.215 | 815.426 | 
500k mixed MCP median ms | 4.608 | 3.042 | 
500k mixed MCP max ms | 5.141 | 7.385 | 
rust-analyzer shared QPS | 1194.511 | 1208.731 | +1.19%
rust-analyzer shared p95 ms | 8.858 | 8.636 | 
rust-analyzer independent QPS | 924.471 | 921.819 | -0.11%
rust-analyzer independent p95 ms | 15.738 | 16.506 | 
django shared QPS | 1477.064 | 1512.897 | +2.12%
django shared p95 ms | 7.152 | 7.008 | 
django independent QPS | 1121.916 | 1137.287 | +0.95%
django independent p95 ms | 14.340 | 13.466 | 
