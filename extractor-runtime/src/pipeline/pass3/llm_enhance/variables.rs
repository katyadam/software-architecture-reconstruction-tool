use models::{ConfigurationData, configuration::assign_service};

pub(super) fn microservice_for_file(file_path: &str, config: &ConfigurationData) -> String {
    assign_service(file_path, &config.service_descriptions)
        .map(|s| s.name.clone())
        .unwrap_or_default()
}
