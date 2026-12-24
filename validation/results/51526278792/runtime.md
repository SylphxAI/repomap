Metric | Baseline | Candidate | Median paired QPS change
---|---:|---:|---:
local first CLI ms | 442.173 | 434.968 | 
local cached CLI median ms | 444.149 | 440.098 | 
local warm MCP median ms | 1.274 | 1.195 | 
mounted first CLI ms | 13.924 | 13.235 | 
mounted cached CLI median ms | 15.033 | 12.943 | 
mounted warm MCP median ms | 1.394 | 1.304 | 
fresh consumer median ms | 72.137 | 73.419 | 
64 independent mounted agents, total USS MiB | 882.133 | 764.652 | 
500k mixed MCP median ms | 3.063 | 2.598 | 
500k mixed MCP max ms | 4.656 | 4.043 | 
rust-analyzer shared QPS | 1387.400 | 1379.384 | +2.02%
rust-analyzer shared p95 ms | 7.543 | 7.467 | 
rust-analyzer independent QPS | 900.917 | 1037.592 | +13.11%
rust-analyzer independent p95 ms | 17.090 | 14.110 | 
django shared QPS | 1822.299 | 1913.999 | +5.03%
django shared p95 ms | 5.920 | 5.828 | 
django independent QPS | 1297.574 | 1435.322 | +13.48%
django independent p95 ms | 12.406 | 11.591 | 
