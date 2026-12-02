//! Wire-protocol compatibility flavors.
//!
//! Domestic databases often speak the MySQL or PostgreSQL wire protocol while
//! differing in DDL, catalog contents and function support. A flavor refines
//! `driver` (which selects the protocol implementation) with the concrete
//! engine, so defaults, detection and display names stay in one place.

#[derive(Clone, Copy, Debug)]
pub struct Flavor {
    /// Stable id persisted in `ConnectionConfig.flavor`.
    pub id: &'static str,
    /// Prose name used in labels and warnings.
    pub label: &'static str,
    /// Driver that implements the wire protocol.
    pub driver: &'static str,
    /// Port used when the connection leaves the port at 0.
    pub default_port: u16,
    /// Lowercase substrings that identify the engine in the server version.
    pub markers: &'static [&'static str],
}

/// MySQL-protocol flavors. Keep in sync with `src/lib/flavors.ts`.
pub const MYSQL_FLAVORS: &[Flavor] = &[
    Flavor {
        id: "oceanbase",
        label: "OceanBase",
        driver: "mysql",
        default_port: 2881,
        markers: &["oceanbase"],
    },
    Flavor {
        id: "tidb",
        label: "TiDB",
        driver: "mysql",
        default_port: 4000,
        markers: &["tidb"],
    },
    // More specific PolarDB brands are checked before the generic marker, so a
    // PolarDB-X build string is not reported as PolarDB for MySQL.
    Flavor {
        id: "polardbx",
        label: "PolarDB-X",
        driver: "mysql",
        default_port: 3306,
        markers: &["polardbx", "polardb-x", "tddl", "x-cluster"],
    },
    Flavor {
        id: "polardb_mysql",
        label: "PolarDB for MySQL",
        driver: "mysql",
        default_port: 3306,
        markers: &["polardb"],
    },
    Flavor {
        id: "tdsql",
        label: "TDSQL for MySQL",
        driver: "mysql",
        default_port: 3306,
        markers: &["tdsql", "txsql"],
    },
    // GBase 8a speaks MySQL but does not implement server-side prepared
    // statements (COM_STMT_PREPARE); sqlx metadata queries cannot run there
    // yet, so it is intentionally not offered until a text-protocol path
    // exists.
    Flavor {
        id: "greatsql",
        label: "GreatSQL",
        driver: "mysql",
        default_port: 3306,
        markers: &["greatsql"],
    },
    Flavor {
        id: "goldendb",
        label: "GoldenDB",
        driver: "mysql",
        default_port: 3306,
        // GoldenDB usually reports a plain MySQL version; these markers only
        // match when the vendor variable or build string is present.
        markers: &["goldendb", "gdb_version"],
    },
    Flavor {
        id: "mariadb",
        label: "MariaDB",
        driver: "mysql",
        default_port: 3306,
        markers: &["mariadb"],
    },
];

/// PostgreSQL-protocol flavors. Keep in sync with `src/lib/flavors.ts`.
pub const POSTGRES_FLAVORS: &[Flavor] = &[
    Flavor {
        id: "kingbase",
        label: "KingbaseES",
        driver: "postgres",
        default_port: 54321,
        markers: &["kingbase"],
    },
    // openGauss-derived engines are checked before the openGauss marker so a
    // branded kernel still reports its own name.
    Flavor {
        id: "panweidb",
        label: "PanWeiDB",
        driver: "postgres",
        default_port: 5432,
        markers: &["panweidb", "panwei"],
    },
    Flavor {
        id: "gbase8c",
        label: "GBase 8c",
        driver: "postgres",
        default_port: 5432,
        markers: &["gbase 8c", "gbase8c"],
    },
    // Every branded openGauss derivative must be listed before the generic
    // `opengauss` marker: their version strings often still mention the
    // upstream kernel.
    Flavor {
        id: "vastbase",
        label: "Vastbase",
        driver: "postgres",
        default_port: 5432,
        markers: &["vastbase"],
    },
    Flavor {
        id: "highgo",
        label: "HighGo",
        driver: "postgres",
        default_port: 5866,
        markers: &["highgo"],
    },
    Flavor {
        id: "mogdb",
        label: "MogDB",
        driver: "postgres",
        default_port: 5432,
        markers: &["mogdb"],
    },
    Flavor {
        id: "ivorysql",
        label: "IvorySQL",
        driver: "postgres",
        default_port: 5432,
        markers: &["ivorysql"],
    },
    Flavor {
        id: "opengauss",
        label: "openGauss",
        driver: "postgres",
        default_port: 5432,
        markers: &["opengauss"],
    },
    Flavor {
        id: "gaussdb",
        label: "GaussDB",
        driver: "postgres",
        default_port: 8000,
        markers: &["gaussdb"],
    },
    Flavor {
        id: "polardb_pg",
        label: "PolarDB for PostgreSQL",
        driver: "postgres",
        default_port: 1921,
        markers: &["polardb"],
    },
    Flavor {
        id: "antdb",
        label: "AntDB",
        driver: "postgres",
        default_port: 5432,
        markers: &["antdb"],
    },
];

pub fn find(id: &str) -> Option<&'static Flavor> {
    MYSQL_FLAVORS
        .iter()
        .chain(POSTGRES_FLAVORS)
        .find(|flavor| flavor.id == id)
}

/// Whether `id` is a known flavor of `driver`. An empty flavor always matches.
pub fn accepts(driver: &str, id: &str) -> bool {
    id.is_empty() || find(id).is_some_and(|flavor| flavor.driver == driver)
}

pub fn default_port(driver: &str, id: &str) -> Option<u16> {
    find(id)
        .filter(|flavor| flavor.driver == driver)
        .map(|flavor| flavor.default_port)
}

/// Database opened when the connection leaves the database blank. Engines
/// that do not initialize a `postgres` database need their own default.
pub fn default_database(driver: &str, id: &str) -> Option<&'static str> {
    if driver != "postgres" {
        return None;
    }
    match id {
        "kingbase" => Some("test"),
        "highgo" => Some("highgo"),
        _ => None,
    }
}

/// Identify the engine from the server version string.
pub fn detect(driver: &str, version: &str) -> String {
    let lower = version.to_ascii_lowercase();
    let flavors = match driver {
        "mysql" => MYSQL_FLAVORS,
        "postgres" => POSTGRES_FLAVORS,
        _ => return String::new(),
    };
    flavors
        .iter()
        .find(|flavor| flavor.markers.iter().any(|marker| lower.contains(marker)))
        .map(|flavor| flavor.id.to_string())
        .unwrap_or_default()
}

/// Prose engine name, falling back to the bare driver name.
pub fn label(driver: &str, id: &str) -> String {
    if let Some(flavor) = find(id).filter(|flavor| flavor.driver == driver) {
        return flavor.label.to_string();
    }
    match driver {
        "mysql" => "MySQL",
        "postgres" => "PostgreSQL",
        "sqlite" => "SQLite",
        "mongodb" => "MongoDB",
        "redis" => "Redis",
        other => other,
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_mysql_family_engines() {
        assert_eq!(detect("mysql", "5.7.25-OceanBase_CE-v4.3.0.0"), "oceanbase");
        assert_eq!(detect("mysql", "8.0.11-TiDB-v7.5.0"), "tidb");
        assert_eq!(detect("mysql", "8.0.32-24.2.3.0-PolarDB"), "polardb_mysql");
        assert_eq!(detect("mysql", "8.0.24-TXSQL-1.0"), "tdsql");
        assert_eq!(detect("mysql", "8.0.32-25-GreatSQL"), "greatsql");
        // GreatSQL normally reports a plain number in VERSION() and puts the
        // brand in version_comment, which connections.rs inspects separately.
        assert_eq!(
            detect("mysql", "GreatSQL, Release 27, Revision 0"),
            "greatsql"
        );
        assert_eq!(detect("mysql", "5.7.25-TDDL-5.4.19"), "polardbx");
        assert_eq!(detect("mysql", "8.0.32-X-Cluster-8.4.0"), "polardbx");
        // The generic `polardb` marker must not win over the more specific one.
        assert_eq!(detect("mysql", "8.0.32-PolarDB-X 2.0"), "polardbx");
        assert_eq!(detect("mysql", "GoldenDB 8.0.25"), "goldendb");
        assert_eq!(detect("mysql", "8.0.36"), "");
        assert_eq!(detect("mysql", "MySQL Community Server - GPL"), "");
        assert_eq!(detect("mysql", "10.11.6-MariaDB"), "mariadb");
    }

    #[test]
    fn detects_postgres_family_engines() {
        assert_eq!(
            detect("postgres", "PostgreSQL 14.5 (KingbaseES V009R001C001B0025)"),
            "kingbase"
        );
        assert_eq!(detect("postgres", "(openGauss 5.0.0 build)"), "opengauss");
        assert_eq!(
            detect("postgres", "PostgreSQL 9.2.4 (GaussDB 503.1.0 build)"),
            "gaussdb"
        );
        assert_eq!(
            detect("postgres", "PostgreSQL 14.8 (PolarDB 2.0 build)"),
            "polardb_pg"
        );
        assert_eq!(detect("postgres", "PostgreSQL 14.5 (Vastbase G100)"), "vastbase");
        // Branded openGauss derivatives win even when the version string still
        // names the upstream kernel.
        assert_eq!(
            detect("postgres", "PostgreSQL 9.2.4 (openGauss 3.0.0, Vastbase G100)"),
            "vastbase"
        );
        assert_eq!(detect("postgres", "PostgreSQL 9.2.4 (openGauss 2.0.0, MogDB 5.0)"), "mogdb");
        assert_eq!(detect("postgres", "PostgreSQL 12.4 (HighGo Database 6.0)"), "highgo");
        assert_eq!(detect("postgres", "PostgreSQL 9.2.4 (MogDB 3.0.0)"), "mogdb");
        assert_eq!(detect("postgres", "PostgreSQL 16.4 (IvorySQL 3.3)"), "ivorysql");
        assert_eq!(detect("postgres", "PostgreSQL 12.4 (AntDB 5.0)"), "antdb");
        assert_eq!(
            detect("postgres", "PostgreSQL 14.5 (PanWeiDB 3.0)"),
            "panweidb"
        );
        assert_eq!(
            detect("postgres", "PostgreSQL 9.2.4 (GBase 8c V5.0)"),
            "gbase8c"
        );
        assert_eq!(detect("postgres", "PostgreSQL 15.4"), "");
    }

    #[test]
    fn only_accepts_flavors_of_the_same_driver() {
        assert!(accepts("mysql", ""));
        assert!(accepts("mysql", "oceanbase"));
        assert!(!accepts("mysql", "kingbase"));
        assert!(!accepts("postgres", "tidb"));
    }

    #[test]
    fn flavor_ports_apply_only_to_their_driver() {
        assert_eq!(default_port("mysql", "oceanbase"), Some(2881));
        assert_eq!(default_port("mysql", "tidb"), Some(4000));
        assert_eq!(default_port("mysql", "mariadb"), Some(3306));
        assert_eq!(default_port("postgres", "kingbase"), Some(54321));
        assert_eq!(default_port("postgres", "gaussdb"), Some(8000));
        assert_eq!(default_port("postgres", "polardb_pg"), Some(1921));
        assert_eq!(default_port("postgres", "highgo"), Some(5866));
        assert_eq!(default_port("mysql", "kingbase"), None);
        assert_eq!(default_port("mysql", ""), None);
    }

    #[test]
    fn engine_default_databases() {
        assert_eq!(default_database("postgres", "kingbase"), Some("test"));
        assert_eq!(default_database("postgres", "highgo"), Some("highgo"));
        // Other PostgreSQL kernels initialize a `postgres` database.
        assert_eq!(default_database("postgres", "opengauss"), None);
        assert_eq!(default_database("postgres", "gaussdb"), None);
        assert_eq!(default_database("postgres", ""), None);
        assert_eq!(default_database("mysql", "kingbase"), None);
    }
}
