use super::{PersistenceError, PersistenceErrorKind};
use sourcework_core::shared::error::AppError;
use sourcework_core::shared::ipc::{ApiError, ErrorCode};

fn kind_of(error: sqlx::Error) -> PersistenceErrorKind {
    PersistenceError::from(error).kind()
}

#[test]
fn each_driver_failure_has_its_kind() {
    assert_eq!(
        kind_of(sqlx::Error::RowNotFound),
        PersistenceErrorKind::NotFound
    );
    assert_eq!(
        kind_of(sqlx::Error::PoolTimedOut),
        PersistenceErrorKind::Busy
    );
    assert_eq!(
        kind_of(sqlx::Error::PoolClosed),
        PersistenceErrorKind::Closed
    );
    assert_eq!(
        kind_of(sqlx::Error::Configuration("bad".into())),
        PersistenceErrorKind::Misconfigured
    );
    assert_eq!(
        kind_of(sqlx::Error::WorkerCrashed),
        PersistenceErrorKind::Other
    );
}

#[test]
fn the_message_is_the_drivers() {
    let driver = sqlx::Error::PoolTimedOut;
    let expected = driver.to_string();
    assert_eq!(PersistenceError::from(driver).to_string(), expected);
}

#[test]
fn an_app_error_carries_the_drivers_message() {
    let expected = sqlx::Error::RowNotFound.to_string();
    let app: AppError = PersistenceError::from(sqlx::Error::RowNotFound).into();
    assert!(matches!(app, AppError::Database(message) if message == expected));
}

#[test]
fn the_driver_error_comes_back_for_a_data_function() {
    let error: sqlx::Error = PersistenceError::from(sqlx::Error::PoolClosed).into();
    assert!(matches!(error, sqlx::Error::PoolClosed));
}

#[test]
fn a_busy_driver_is_a_busy_database_with_the_drivers_message() {
    let expected = sqlx::Error::PoolTimedOut.to_string();
    assert!(matches!(
        AppError::from(PersistenceError::from(sqlx::Error::PoolTimedOut)),
        AppError::DatabaseBusy(message) if message == expected
    ));
}

#[test]
fn persistence_error_converts_to_api_error_by_kind() {
    let cases = [
        (
            sqlx::Error::RowNotFound,
            ErrorCode::NotFound,
            "Record not found",
        ),
        (
            sqlx::Error::PoolTimedOut,
            ErrorCode::DatabaseBusy,
            "Database busy",
        ),
        (
            sqlx::Error::PoolClosed,
            ErrorCode::DatabaseConnectionError,
            "Database connection error",
        ),
        (
            sqlx::Error::Configuration("bad url".into()),
            ErrorCode::InvalidConfig,
            "Database configuration error",
        ),
        (
            sqlx::Error::WorkerCrashed,
            ErrorCode::DatabaseError,
            "Database error",
        ),
    ];
    for (error, code, message) in cases {
        let api_err: ApiError = PersistenceError::from(error).into();
        assert_eq!(api_err.code, code);
        assert_eq!(api_err.message, message);
        assert!(api_err.details.is_some());
    }
}

#[test]
fn busy_persistence_error_maps_to_database_busy_wire_code() {
    let err: AppError = PersistenceError::from(sqlx::Error::PoolTimedOut).into();
    assert_eq!(
        serde_json::to_value(ApiError::from(err).code).unwrap(),
        "DATABASE_BUSY"
    );
}
