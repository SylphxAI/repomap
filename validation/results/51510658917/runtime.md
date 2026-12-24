Metric | Baseline | Candidate | Median paired QPS change
---|---:|---:|---:
local first CLI ms | 461.791 | 459.472 | 
local cached CLI median ms | 468.127 | 469.185 | 
local warm MCP median ms | 1.240 | 1.292 | 
mounted first CLI ms | 16.848 | 15.178 | 
mounted cached CLI median ms | 18.252 | 16.293 | 
mounted warm MCP median ms | 1.297 | 1.357 | 
fresh consumer median ms | 94.214 | 94.921 | 
64 independent mounted agents, total USS MiB | 878.207 | 813.988 | 
500k mixed MCP median ms | 4.383 | 3.222 | 
500k mixed MCP max ms | 5.080 | 6.549 | 
rust-analyzer shared QPS | 1489.921 | 1472.698 | -0.43%
rust-analyzer shared p95 ms | 7.037 | 7.070 | 
rust-analyzer independent QPS | 1115.946 | 1100.102 | -2.47%
rust-analyzer independent p95 ms | 14.330 | 15.002 | 
django shared QPS | 1795.590 | 1759.786 | -0.97%
django shared p95 ms | 6.003 | 6.062 | 
django independent QPS | 1318.735 | 1296.851 | -1.09%
django independent p95 ms | 11.873 | 11.980 | 
