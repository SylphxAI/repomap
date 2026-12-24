Metric | Baseline | Candidate | Median paired QPS change
---|---:|---:|---:
local first CLI ms | 562.334 | 571.957 | 
local cached CLI median ms | 561.061 | 565.708 | 
local warm MCP median ms | 1.434 | 1.447 | 
mounted first CLI ms | 19.145 | 17.524 | 
mounted cached CLI median ms | 20.447 | 19.170 | 
mounted warm MCP median ms | 1.451 | 1.513 | 
fresh consumer median ms | 108.840 | 117.645 | 
64 independent mounted agents, total USS MiB | 882.906 | 821.324 | 
500k mixed MCP median ms | 4.828 | 5.443 | 
500k mixed MCP max ms | 6.611 | 11.687 | 
rust-analyzer shared QPS | 1209.095 | 1145.802 | -5.67%
rust-analyzer shared p95 ms | 8.586 | 8.974 | 
rust-analyzer independent QPS | 905.377 | 863.624 | -5.24%
rust-analyzer independent p95 ms | 15.592 | 16.586 | 
django shared QPS | 1494.820 | 1427.490 | -4.41%
django shared p95 ms | 6.837 | 7.309 | 
django independent QPS | 1126.653 | 1052.438 | -6.54%
django independent p95 ms | 13.859 | 14.700 | 
