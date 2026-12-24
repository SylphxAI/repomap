Metric | Baseline | Candidate | Median paired QPS change
---|---:|---:|---:
local first CLI ms | 503.316 | 494.151 | 
local cached CLI median ms | 500.221 | 484.469 | 
local warm MCP median ms | 1.211 | 1.177 | 
mounted first CLI ms | 16.260 | 15.324 | 
mounted cached CLI median ms | 18.281 | 16.440 | 
mounted warm MCP median ms | 1.298 | 1.239 | 
fresh consumer median ms | 96.641 | 94.988 | 
64 independent mounted agents, total USS MiB | 879.258 | 826.465 | 
500k mixed MCP median ms | 4.611 | 3.147 | 
500k mixed MCP max ms | 5.998 | 6.908 | 
rust-analyzer shared QPS | 1420.105 | 1460.649 | +2.41%
rust-analyzer shared p95 ms | 7.405 | 7.089 | 
rust-analyzer independent QPS | 1090.313 | 1105.743 | +1.30%
rust-analyzer independent p95 ms | 13.350 | 14.235 | 
django shared QPS | 1826.311 | 1857.461 | +1.71%
django shared p95 ms | 5.911 | 5.755 | 
django independent QPS | 1358.758 | 780.730 | -42.94%
django independent p95 ms | 11.753 | 14.053 | 
