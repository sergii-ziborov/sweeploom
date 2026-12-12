use super::*;
use crate::win::calc::split;

const STAT_A: &str = "cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 50 0 25 400 25 0 0 0 0 0\ncpu1 50 0 25 400 25 0 0 0 0 0\nintr 1000 1 2 3\nctxt 5000\nbtime 1\nprocs_running 3\nprocs_blocked 0\n";
const STAT_B: &str = "cpu  160 0 70 880 50 5 5 0 0 0\ncpu0 80 0 35 440 25 0 0 0 0 0\ncpu1 80 0 35 440 25 5 5 0 0 0\nintr 1600 1 2 3\nctxt 6000\nprocs_running 2\n";

#[test]
fn proc_stat_gives_a_split_counts_and_runnable_threads() {
    let (a, b) = (stat(STAT_A), stat(STAT_B));
    assert_eq!(
        (a.cpus, a.ctxt, a.intr, a.running),
        (2, 5000, 1000, Some(3))
    );
    let s = split(a.times, b.times).unwrap();
    // 170 ticks: 80 idle, 60 user, 20 system, 5 irq, 5 softirq.
    assert!((s.total - 52.94).abs() < 0.1, "{}", s.total);
    assert!((s.user - 35.29).abs() < 0.1);
    assert!((s.interrupt - 2.94).abs() < 0.1 && (s.dpc - 2.94).abs() < 0.1);
    assert!((s.kernel - 11.76).abs() < 0.1);
}

const MEMINFO: &str = "MemTotal:       16000000 kB\nMemFree:         2000000 kB\nMemAvailable:    8000000 kB\nBuffers:          500000 kB\nCached:          5000000 kB\nSwapTotal:       4000000 kB\nSwapFree:        3000000 kB\nDirty:              1000 kB\nWriteback:             0 kB\nShmem:            200000 kB\nSlab:             700000 kB\nSReclaimable:     400000 kB\nSUnreclaim:       300000 kB\nCommitLimit:    12000000 kB\nCommitted_AS:   10000000 kB\nHugePages_Total:       0\n";

#[test]
fn meminfo_gives_used_cache_free_swap_and_commit() {
    let info = meminfo(MEMINFO);
    assert_eq!(
        info["HugePages_Total"], 0,
        "values without kB stay as they are"
    );
    let mem = mem_parts(&info);
    let k = 1024_u64;
    assert_eq!(mem.total, 16_000_000 * k);
    assert_eq!(mem.used(), 8_000_000 * k);
    assert_eq!(
        mem.cached,
        Some((5_000_000 + 500_000 + 400_000 - 200_000) * k)
    );
    assert_eq!(mem.free, Some(2_000_000 * k));
    assert_eq!(mem.swap_used, Some(1_000_000 * k));
    assert_eq!(
        (mem.commit_used, mem.commit_limit),
        (Some(10_000_000 * k), Some(12_000_000 * k))
    );
    let old = mem_parts(&meminfo(
        "MemTotal: 100 kB\nMemFree: 10 kB\nCached: 20 kB\n",
    ));
    assert_eq!(
        old.available,
        30 * k,
        "kernels before 3.14 have no MemAvailable"
    );
}

#[test]
fn psi_vmstat_loadavg_and_swaps_parse() {
    let psi = "some avg10=1.53 avg60=0.40 avg300=0.10 total=123\nfull avg10=0.20 avg60=0.00 avg300=0.00 total=9\n";
    assert_eq!(psi_some_avg10(psi), Some(1.53));
    assert_eq!(psi_some_avg10(""), None);
    let vm = vmstat("pgfault 1000\npgmajfault 25\npswpout 3\n");
    assert_eq!(
        (vm["pgfault"], vm["pgmajfault"], vm["pswpout"]),
        (1000, 25, 3)
    );
    assert_eq!(loadavg("0.52 0.58 0.59 2/1234 5678\n"), Some((2, 1234)));
    assert_eq!(loadavg("garbage"), None);
    let swap = swaps("Filename Type Size Used Priority\n/swapfile file 4194300 1024 -2\n");
    assert_eq!(swap[0].path, "/swapfile");
    assert_eq!(
        (swap[0].size, swap[0].used),
        (4_194_300 * 1024, 1024 * 1024)
    );
}

#[test]
fn net_dev_route_and_resolv_parse_and_kinds_follow_names() {
    let dev = "Inter-|   Receive                                                |  Transmit\n face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n    lo: 100 1 0 0 0 0 0 0 100 1 0 0 0 0 0 0\n wlan0: 5000 40 0 0 0 0 0 0 3000 30 0 0 0 0 0 0\n";
    let rows = net_dev(dev);
    assert_eq!(rows[1], ("wlan0".to_owned(), 5000, 3000));
    let route = "Iface\tDestination\tGateway \tFlags\nwlan0\t00000000\t0101A8C0\t0003\nwlan0\t0001A8C0\t00000000\t0001\n";
    assert_eq!(gateways(route)["wlan0"], vec!["192.168.1.1".to_owned()]);
    assert_eq!(
        nameservers("# x\nnameserver 1.1.1.1\nnameserver  8.8.8.8\n"),
        vec!["1.1.1.1", "8.8.8.8"]
    );
    assert_eq!(if_kind("wlp2s0", false), IfKind::Wifi);
    assert_eq!(if_kind("enp3s0", false), IfKind::Ethernet);
    assert_eq!(if_kind("wg0", false), IfKind::Vpn);
    assert_eq!(if_kind("wwan0", false), IfKind::Cellular);
    assert_eq!(if_kind("docker0", false), IfKind::Other);
    assert_eq!(if_kind("x", true), IfKind::Wifi);
}

#[test]
fn cpuinfo_counts_packages_cores_and_threads() {
    let text = "processor\t: 0\nmodel name\t: Example CPU\nphysical id\t: 0\ncore id\t: 0\n\nprocessor\t: 1\nmodel name\t: Example CPU\nphysical id\t: 0\ncore id\t: 0\n\nprocessor\t: 2\nphysical id\t: 0\ncore id\t: 1\n\n";
    assert_eq!(cpuinfo(text), (Some("Example CPU".to_owned()), 1, 2, 3));
    assert_eq!(cpuinfo("processor : 0\nModel : Raspberry Pi\n").3, 1);
}
