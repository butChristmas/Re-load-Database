use std::io::{self, BufRead, Write};
use std::net::SocketAddr;
use std::path::Path;
use std::process::ExitCode;

use zeroize::Zeroizing;

#[tokio::main]
async fn main() -> ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let Some(argument) = args.first() else {
        print_help();
        return ExitCode::SUCCESS;
    };

    match argument.as_str() {
        "--help" | "-h" => {
            if args.len() != 1 {
                print_help();
                return ExitCode::from(2);
            }
            print_help();
            ExitCode::SUCCESS
        }
        "--version" | "-V" => {
            if args.len() != 1 {
                print_help();
                return ExitCode::from(2);
            }
            print_version();
            ExitCode::SUCCESS
        }
        "serve" => {
            if args.len() != 2 {
                print_help();
                return ExitCode::from(2);
            }
            let path = &args[1];
            match run_api(Path::new(path)).await {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("re-load-database: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        "backup" => {
            if args.len() != 3 {
                print_help();
                return ExitCode::from(2);
            }
            match run_backup(Path::new(&args[1]), Path::new(&args[2])) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("re-load-database: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        "verify" => {
            if args.len() != 2 {
                print_help();
                return ExitCode::from(2);
            }
            match run_verify(Path::new(&args[1])) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("re-load-database: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        "compact" => {
            if args.len() != 3 {
                print_help();
                return ExitCode::from(2);
            }
            match run_compact(Path::new(&args[1]), Path::new(&args[2])) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("re-load-database: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        "rekey" => {
            if args.len() != 3 {
                print_help();
                return ExitCode::from(2);
            }
            match run_rekey(Path::new(&args[1]), Path::new(&args[2])) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("re-load-database: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        "restore" => {
            if args.len() != 3 {
                print_help();
                return ExitCode::from(2);
            }
            match run_restore(Path::new(&args[1]), Path::new(&args[2])) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("re-load-database: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        "security" => match run_security_command(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("re-load-database: {error}");
                ExitCode::FAILURE
            }
        },
        _ if args.len() != 1 => {
            print_help();
            ExitCode::from(2)
        }
        _ => match run_repl(Path::new(argument)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("re-load-database: {error}");
                ExitCode::FAILURE
            }
        },
    }
}

fn run_security_command(args: &[String]) -> io::Result<()> {
    if args.get(1).map(String::as_str) == Some("init") && args.len() == 3 {
        let path = Path::new(&args[2]);
        if path.exists() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "security sidecar already exists",
            ));
        }
        let password = prompt_password("Security sidecar passphrase: ")?;
        let confirmation = prompt_password("Confirm security sidecar passphrase: ")?;
        if password.as_str() != confirmation.as_str() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "security sidecar passphrase confirmation did not match",
            ));
        }
        re_load_database::security::AccountStore::new().save(path, password.as_str())?;
        println!("security sidecar initialized");
        return Ok(());
    }

    if args
        .get(1..3)
        .is_some_and(|values| values[0] == "account" && values[1] == "add")
        && args.len() == 6
    {
        let path = Path::new(&args[3]);
        let name = &args[4];
        let role: re_load_database::security::Role = args[5]
            .parse()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "unknown security role"))?;
        let sidecar_password = prompt_password("Security sidecar passphrase: ")?;
        let mut accounts =
            re_load_database::security::AccountStore::load(path, sidecar_password.as_str())?;
        let account_password = prompt_password("New account passphrase: ")?;
        let confirmation = prompt_password("Confirm account passphrase: ")?;
        if account_password.as_str() != confirmation.as_str() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "account passphrase confirmation did not match",
            ));
        }
        accounts.create(name, account_password.as_str(), &[role])?;
        accounts.save(path, sidecar_password.as_str())?;
        println!("account created");
        return Ok(());
    }

    if args
        .get(1..3)
        .is_some_and(|values| values[0] == "account" && values[1] == "list")
        && args.len() == 4
    {
        let path = Path::new(&args[3]);
        let sidecar_password = prompt_password("Security sidecar passphrase: ")?;
        let accounts =
            re_load_database::security::AccountStore::load(path, sidecar_password.as_str())?;
        let mut entries: Vec<_> = accounts
            .accounts()
            .map(|account| (account.name().to_owned(), account.roles()))
            .collect();
        entries.sort_by(|left, right| left.0.cmp(&right.0));
        for (name, roles) in entries {
            let roles: Vec<String> = roles.iter().map(ToString::to_string).collect();
            println!("{}: {}", name, roles.join(","));
        }
        return Ok(());
    }

    if args
        .get(1..3)
        .is_some_and(|values| values[0] == "account" && values[1] == "mfa-enroll")
        && args.len() == 5
    {
        let path = Path::new(&args[3]);
        let name = &args[4];
        let sidecar_password = prompt_password("Security sidecar passphrase: ")?;
        let mut accounts =
            re_load_database::security::AccountStore::load(path, sidecar_password.as_str())?;
        let account_password = prompt_password("Account passphrase: ")?;
        let id = accounts.authenticate(name, account_password.as_str())?;
        let provision = accounts.enroll_mfa(id)?;
        accounts.save(path, sidecar_password.as_str())?;
        println!("MFA provisioning secret:");
        println!("{provision}");
        println!("Store this secret securely and enroll it in a TOTP authenticator.");
        return Ok(());
    }

    if args
        .get(1..3)
        .is_some_and(|values| values[0] == "account" && values[1] == "deactivate")
        && args.len() == 5
    {
        let path = Path::new(&args[3]);
        let name = &args[4];
        let sidecar_password = prompt_password("Security sidecar passphrase: ")?;
        let mut accounts =
            re_load_database::security::AccountStore::load(path, sidecar_password.as_str())?;
        let id = accounts
            .account_id_by_name(name)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "account not found"))?;
        accounts.set_active(id, false)?;
        accounts.save(path, sidecar_password.as_str())?;
        println!("account deactivated");
        return Ok(());
    }

    if args
        .get(1..3)
        .is_some_and(|values| values[0] == "account" && values[1] == "roles")
        && args.len() >= 6
    {
        let path = Path::new(&args[3]);
        let name = &args[4];
        let roles: Result<Vec<_>, ()> = args[5..].iter().map(|role| role.parse()).collect();
        let roles = roles
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "unknown security role"))?;
        let sidecar_password = prompt_password("Security sidecar passphrase: ")?;
        let mut accounts =
            re_load_database::security::AccountStore::load(path, sidecar_password.as_str())?;
        let id = accounts
            .account_id_by_name(name)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "account not found"))?;
        accounts.set_roles(id, &roles)?;
        accounts.save(path, sidecar_password.as_str())?;
        println!("account roles updated");
        return Ok(());
    }

    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        "usage: security init <sidecar> | security account add <sidecar> <name> <role> | security account list <sidecar> | security account mfa-enroll <sidecar> <name> | security account deactivate <sidecar> <name> | security account roles <sidecar> <name> <role>...",
    ))
}

async fn run_api(path: &Path) -> io::Result<()> {
    let password = Zeroizing::new(std::env::var("RELOAD_DB_PASSWORD").map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "RELOAD_DB_PASSWORD must be set to open the database",
        )
    })?);
    let api_token = Zeroizing::new(std::env::var("RELOAD_DB_API_TOKEN").map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "RELOAD_DB_API_TOKEN must be set before starting the API",
        )
    })?);
    let token = re_load_database::service::ApiToken::new(api_token.as_bytes())?;
    let database = re_load_database::Database::open_encrypted(path, password.as_str())?;
    let address = api_address_from_environment()?;
    if let Ok(sidecar) = std::env::var("RELOAD_DB_SECURITY_SIDECAR") {
        let sidecar_password =
            Zeroizing::new(std::env::var("RELOAD_DB_SECURITY_PASSWORD").map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "RELOAD_DB_SECURITY_PASSWORD must be set when RELOAD_DB_SECURITY_SIDECAR is set",
                )
            })?);
        let accounts = re_load_database::security::AccountStore::load(
            Path::new(&sidecar),
            sidecar_password.as_str(),
        )?;
        return re_load_database::service::serve_with_security(database, token, address, accounts)
            .await;
    }
    re_load_database::service::serve(database, token, address).await
}

fn api_address_from_environment() -> io::Result<SocketAddr> {
    let address = match std::env::var("RELOAD_DB_BIND_ADDRESS") {
        Ok(address) => address,
        Err(std::env::VarError::NotPresent) => "127.0.0.1:8731".to_owned(),
        Err(error) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("RELOAD_DB_BIND_ADDRESS cannot be read: {error}"),
            ));
        }
    };
    parse_api_address(&address)
}

fn parse_api_address(address: &str) -> io::Result<SocketAddr> {
    let address = address.parse::<SocketAddr>().map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "RELOAD_DB_BIND_ADDRESS must be an IP:port SocketAddr",
        )
    })?;
    if !address.ip().is_loopback() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "RELOAD_DB_BIND_ADDRESS must use a loopback IP",
        ));
    }
    Ok(address)
}

fn run_repl(path: &Path) -> io::Result<()> {
    let mut database = open_interactive_database(path)?;
    eprintln!(
        "Beta: no comprehensive independent security approval; \
         do not use with production data."
    );
    eprintln!("Enter :help for commands or :quit to exit.");

    let stdin = io::stdin();
    let mut lines = stdin.lock().lines();
    loop {
        eprint!("re-load> ");
        io::stderr().flush()?;
        let Some(line) = lines.next() else {
            return Ok(());
        };
        let line = line?;
        match line.trim() {
            ":quit" | ":q" => return Ok(()),
            ":help" => {
                println!(
                    "PUT \"key\" \"value\"; GET \"key\"; DELETE \"key\"; \
                     SCAN PREFIX \"prefix\"; :quit"
                );
            }
            "" => {}
            query => match execute_repl_query(&mut database, query) {
                Ok(re_load_database::query::QueryResult::Applied) => println!("OK"),
                Ok(re_load_database::query::QueryResult::Value(None)) => println!("NOT FOUND"),
                Ok(re_load_database::query::QueryResult::Value(Some(value))) => {
                    println!("{}", display_value(value));
                }
                Ok(re_load_database::query::QueryResult::Rows(rows)) => {
                    println!("{} row(s)", rows.len());
                    for (key, value) in rows {
                        println!("{} -> {}", display_value(key), display_value(value));
                    }
                }
                Err(error @ re_load_database::query::QueryError::Storage(_)) => {
                    return Err(io::Error::other(error));
                }
                Err(error) => eprintln!("{error}"),
            },
        }
    }
}

fn run_backup(database_path: &Path, destination: &Path) -> io::Result<()> {
    let password = prompt_password("Database passphrase: ")?;
    let mut database =
        re_load_database::Database::open_encrypted(database_path, password.as_str())?;
    database.backup_to(destination)?;
    println!("backup created");
    Ok(())
}

fn run_verify(database_path: &Path) -> io::Result<()> {
    let password = prompt_password("Database passphrase: ")?;
    let mut database =
        re_load_database::Database::open_encrypted(database_path, password.as_str())?;
    database.verify_integrity()?;
    println!("integrity verified");
    Ok(())
}

fn run_compact(database_path: &Path, destination: &Path) -> io::Result<()> {
    let password = prompt_password("Database passphrase: ")?;
    let mut database =
        re_load_database::Database::open_encrypted(database_path, password.as_str())?;
    database.compact_copy_to(destination)?;
    println!("compacted copy created");
    Ok(())
}

fn run_rekey(database_path: &Path, destination: &Path) -> io::Result<()> {
    let password = prompt_password("Database passphrase: ")?;
    let mut database =
        re_load_database::Database::open_encrypted(database_path, password.as_str())?;
    let new_password = prompt_password("New database passphrase: ")?;
    let confirmation = prompt_password("Confirm new database passphrase: ")?;
    if new_password.as_str() != confirmation.as_str() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "new passphrase confirmation did not match",
        ));
    }
    database.rekeyed_copy_to(destination, new_password.as_str())?;
    println!("rekeyed copy created");
    Ok(())
}

fn run_restore(backup_path: &Path, destination: &Path) -> io::Result<()> {
    let password = prompt_password("Backup passphrase: ")?;
    re_load_database::Database::restore_encrypted_backup(
        backup_path,
        destination,
        password.as_str(),
    )?;
    println!("backup restored");
    Ok(())
}

fn prompt_password(prompt: &str) -> io::Result<Zeroizing<String>> {
    rpassword::prompt_password(prompt)
        .map(Zeroizing::new)
        .map_err(io::Error::other)
}

fn execute_repl_query(
    database: &mut re_load_database::Database,
    query: &str,
) -> Result<re_load_database::query::QueryResult, re_load_database::query::QueryError> {
    match re_load_database::query::execute(database, query) {
        Err(re_load_database::query::QueryError::Parse(_)) if query.contains(';') => {
            re_load_database::query::execute_batch(database, query)
        }
        result => result,
    }
}

fn open_interactive_database(path: &Path) -> io::Result<re_load_database::Database> {
    if path.try_exists()? {
        let password = Zeroizing::new(rpassword::prompt_password("Database passphrase: ")?);
        re_load_database::Database::open_encrypted(path, password.as_str())
    } else {
        let password = Zeroizing::new(rpassword::prompt_password("New database passphrase: ")?);
        let confirmation = Zeroizing::new(rpassword::prompt_password("Confirm passphrase: ")?);
        if password.as_str() != confirmation.as_str() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "passphrase confirmation did not match",
            ));
        }
        re_load_database::Database::create_encrypted(path, password.as_str())
    }
}

fn display_value(value: Vec<u8>) -> String {
    match String::from_utf8(value) {
        Ok(text) => format!("{text:?}"),
        Err(error) => {
            let mut hex = String::with_capacity(2 + error.as_bytes().len() * 2);
            hex.push_str("0x");
            for byte in error.as_bytes() {
                hex.push(char::from(b"0123456789abcdef"[(byte >> 4) as usize]));
                hex.push(char::from(b"0123456789abcdef"[(byte & 0x0f) as usize]));
            }
            hex
        }
    }
}

fn print_help() {
    println!(
        "Re-load • Database {} (Beta)\n\
         Encrypted local key-value database.\n\
         Use a strong passphrase; losing it means losing access to the data.\n\
         No comprehensive independent security approval; not for production use.\n\n\
         Usage:\n\
           re-load-database <database-file>\n\
           re-load-database serve <database-file>\n\
           re-load-database backup <database-file> <destination>\n\
           re-load-database verify <database-file>\n\
           re-load-database compact <database-file> <destination>\n\
           re-load-database rekey <database-file> <destination>\n\
           re-load-database restore <backup-file> <destination>\n\
           re-load-database security init <sidecar>\n\
           re-load-database security account add <sidecar> <name> <role>\n\
           re-load-database security account list <sidecar>\n\
           re-load-database security account mfa-enroll <sidecar> <name>\n\
           re-load-database security account deactivate <sidecar> <name>\n\
           re-load-database security account roles <sidecar> <name> <role>...\n\
           re-load-database --help\n\
           re-load-database --version\n\n\
         The beta HTTP API binds only to 127.0.0.1:8731. \
         See docs/api/http-api.md for setup and limits.",
        re_load_database::VERSION
    );
}

fn print_version() {
    println!("re-load-database {} (Beta)", re_load_database::VERSION);
}

#[cfg(test)]
mod tests {
    use super::parse_api_address;

    #[test]
    fn api_address_accepts_loopback() {
        assert_eq!(
            parse_api_address("127.0.0.1:9000").unwrap(),
            "127.0.0.1:9000".parse().unwrap()
        );
        assert_eq!(
            parse_api_address("[::1]:9000").unwrap(),
            "[::1]:9000".parse().unwrap()
        );
    }

    #[test]
    fn api_address_rejects_non_loopback_and_malformed_values() {
        assert!(parse_api_address("0.0.0.0:8731").is_err());
        assert!(parse_api_address("127.0.0.1").is_err());
        assert!(parse_api_address("not-an-address").is_err());
    }
}
