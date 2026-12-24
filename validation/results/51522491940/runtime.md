Metric | Baseline | Candidate | Median paired QPS change
---|---:|---:|---:
local first CLI ms | 583.079 | 565.762 | 
local cached CLI median ms | 569.768 | 570.943 | 
local warm MCP median ms | 1.420 | 1.321 | 
mounted first CLI ms | 18.990 | 17.701 | 
mounted cached CLI median ms | 21.018 | 19.019 | 
mounted warm MCP median ms | 1.458 | 1.384 | 
fresh consumer median ms | 113.102 | 108.371 | 
64 independent mounted agents, total USS MiB | 892.340 | 845.219 | 
500k mixed MCP median ms | 4.823 | 3.214 | 
500k mixed MCP max ms | 5.736 | 7.863 | 
rust-analyzer shared QPS | 1207.510 | 1229.419 | +2.40%
rust-analyzer shared p95 ms | 8.608 | 8.648 | 
rust-analyzer independent QPS | 914.166 | 1018.735 | +12.20%
rust-analyzer independent p95 ms | 15.833 | 14.016 | 
django shared QPS | 1459.240 | 1508.006 | +2.84%
django shared p95 ms | 7.365 | 6.989 | 
django independent QPS | 1113.524 | 1271.953 | +12.00%
django independent p95 ms | 13.935 | 12.615 | 
