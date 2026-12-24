Metric | Baseline | Candidate | Median paired QPS change
---|---:|---:|---:
local first CLI ms | 383.596 | 375.849 | 
local cached CLI median ms | 373.376 | 373.069 | 
local warm MCP median ms | 0.897 | 0.927 | 
mounted first CLI ms | 15.186 | 13.393 | 
mounted cached CLI median ms | 15.750 | 13.858 | 
mounted warm MCP median ms | 0.901 | 0.941 | 
fresh consumer median ms | 83.239 | 86.439 | 
64 independent mounted agents, total USS MiB | 889.957 | 815.656 | 
500k mixed MCP median ms | 3.219 | 2.500 | 
500k mixed MCP max ms | 3.757 | 5.620 | 
rust-analyzer shared QPS | 2174.946 | 2198.391 | +0.78%
rust-analyzer shared p95 ms | 4.901 | 5.049 | 
rust-analyzer independent QPS | 1447.455 | 1144.719 | -21.69%
rust-analyzer independent p95 ms | 11.196 | 13.944 | 
django shared QPS | 2555.622 | 2545.321 | +0.47%
django shared p95 ms | 4.430 | 4.779 | 
django independent QPS | 1691.104 | 1403.462 | -17.70%
django independent p95 ms | 9.598 | 12.008 | 
