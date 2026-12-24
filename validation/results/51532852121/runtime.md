Four snapshot pairs (ABBA); median of trial summaries. 12 paired load rounds; 1 scale pair.

Metric | Baseline | Candidate | Median paired QPS change
---|---:|---:|---:
local first CLI ms | 498.860 | 511.134 | 
local cached CLI median ms | 492.490 | 500.842 | 
local warm MCP median ms | 1.247 | 1.150 | 
mounted first CLI ms | 16.821 | 15.003 | 
mounted cached CLI median ms | 18.555 | 15.821 | 
mounted warm MCP median ms | 1.315 | 1.165 | 
fresh consumer median ms | 97.909 | 96.799 | 
64 independent mounted agents, total USS MiB | 878.744 | 776.055 | 
500k mixed MCP median ms | 4.882 | 3.179 | 
500k mixed MCP max ms | 1202.514 | 3.866 | 
rust-analyzer shared QPS | 1377.809 | 1437.867 | +4.68%
rust-analyzer shared p95 ms | 7.619 | 7.408 | 
rust-analyzer independent QPS | 1065.694 | 1232.606 | +13.97%
rust-analyzer independent p95 ms | 14.031 | 12.610 | 
django shared QPS | 1640.272 | 1779.197 | +8.10%
django shared p95 ms | 6.528 | 6.107 | 
django independent QPS | 1246.391 | 1484.655 | +17.45%
django independent p95 ms | 12.432 | 10.568 | 
