Metric | Baseline | Candidate | Median paired QPS change
---|---:|---:|---:
local first CLI ms | 617.001 | 602.217 | 
local cached CLI median ms | 598.490 | 594.041 | 
local warm MCP median ms | 1.516 | 1.460 | 
mounted first CLI ms | 21.708 | 19.596 | 
mounted cached CLI median ms | 22.605 | 21.878 | 
mounted warm MCP median ms | 1.579 | 1.582 | 
fresh consumer median ms | 120.363 | 118.379 | 
64 independent mounted agents, total USS MiB | 889.586 | 903.480 | 
500k mixed MCP median ms | 5.124 | 5.305 | 
500k mixed MCP max ms | 1383.313 | 12.443 | 
rust-analyzer shared QPS | 1145.713 | 1146.401 | -0.54%
rust-analyzer shared p95 ms | 9.289 | 8.967 | 
rust-analyzer independent QPS | 883.881 | 873.664 | -1.26%
rust-analyzer independent p95 ms | 15.938 | 16.769 | 
django shared QPS | 1421.896 | 1430.212 | +0.95%
django shared p95 ms | 7.353 | 7.354 | 
django independent QPS | 1091.108 | 1035.858 | -5.83%
django independent p95 ms | 14.234 | 15.216 | 
