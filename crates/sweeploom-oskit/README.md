# sweeploom-oskit

Small operating-system bridges used by SweepLoom: DPAPI sealing of the vault session key,
Windows Hello capability checks, a folder picker, screen-capture exclusion and popup placement.

On platforms without the feature, every function returns `Unsupported`, `None` or `false`.