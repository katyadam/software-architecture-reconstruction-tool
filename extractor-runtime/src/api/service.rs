use std::collections::HashMap;
use std::path::{Path, PathBuf};

use actix_multipart::{Field, Multipart};
use actix_web::{HttpResponse, Responder, Result};
use awc::body::BoxBody;
use env_scraper::ScopedEnv;
use futures_util::StreamExt as _;
use log::{info, warn};
use models::{api::ProcessFilesIdentifier, ir::evaluted::EvaluatedIR};
use uuid::Uuid;

use crate::{
    api::{
        connectors::{
            manager_connector::ManagerConnector, s3_connector::S3Connector,
            synthesizer_connector::SynthesizerConnector,
        },
        dto::PostFileRecord,
    },
    error::ApiError,
    pipeline::{
        self,
        pass3::{pass_attr, pass_module},
    },
};

pub trait ExtractorRuntimeService {
    async fn process_files(
        &self,
        payload: &mut Multipart,
        process_files_identifier: ProcessFilesIdentifier,
    ) -> Result<ServiceResponse, ApiError>;
}

pub struct ExtractorRuntimeServiceImpl {
    pub manager_connector: ManagerConnector,
    pub synthesizer_connector: SynthesizerConnector,
    pub s3_connector: S3Connector,
}

impl ExtractorRuntimeServiceImpl {
    pub fn new(
        manager_connector: ManagerConnector,
        synthesizer_connector: SynthesizerConnector,
        s3_connector: S3Connector,
    ) -> Self {
        Self {
            manager_connector,
            synthesizer_connector,
            s3_connector,
        }
    }
}

pub enum ServiceResponse {
    FileProcessed,
    NoFileFoundInRequest,
}

impl Responder for ServiceResponse {
    type Body = BoxBody;

    fn respond_to(self, _req: &actix_web::HttpRequest) -> HttpResponse<Self::Body> {
        match self {
            ServiceResponse::FileProcessed => {
                HttpResponse::Ok().body("file processed successfully")
            }
            ServiceResponse::NoFileFoundInRequest => {
                HttpResponse::BadRequest().body("no file found in request")
            }
        }
    }
}

impl ExtractorRuntimeService for ExtractorRuntimeServiceImpl {
    async fn process_files(
        &self,
        payload: &mut Multipart,
        identifier: ProcessFilesIdentifier,
    ) -> Result<ServiceResponse, ApiError> {
        let run_id = Uuid::new_v4();
        let base_dir_path = format!("{}/{run_id}", identifier.codebase_uuid);

        let collected = collect_uploaded_files(payload).await?;
        if collected.is_empty() {
            return Ok(ServiceResponse::NoFileFoundInRequest);
        }

        let evaluated_ir = run_extraction_pipeline(&collected);

        self.s3_connector
            .store_evaluated_ir(evaluated_ir, &base_dir_path)
            .await?;

        self.notify_services(identifier, &collected, &base_dir_path)
            .await?;

        Ok(ServiceResponse::FileProcessed)
    }
}

/// Drain a multipart payload into an in-memory list of `(name, text, size)` tuples.
/// Binary files (non-UTF-8) are skipped with a log message.
async fn collect_uploaded_files(
    payload: &mut Multipart,
) -> Result<Vec<(String, String, i64)>, ApiError> {
    let mut collected: Vec<(String, String, i64)> = Vec::new();

    while let Some(field) = payload.next().await {
        let mut field: Field =
            field.map_err(|_| ApiError::BadRequest("Could not get Payload Field".to_string()))?;

        let Some(file_name) = field
            .content_disposition()
            .and_then(|cd| cd.get_filename().map(|s| s.to_owned()))
        else {
            continue;
        };

        let mut file_bytes: Vec<u8> = Vec::new();
        while let Some(chunk) = field.next().await {
            let data = chunk
                .map_err(|_| ApiError::BadRequest("Cannot get file data from chunk".to_string()))?;
            file_bytes.extend_from_slice(&data);
        }
        info!("Uploaded file: {file_name} ({} bytes)", file_bytes.len());

        match std::str::from_utf8(&file_bytes) {
            Ok(text) => collected.push((file_name, text.to_string(), file_bytes.len() as i64)),
            Err(_) => info!("Skipping non-UTF-8 file: {file_name}"),
        }
    }

    Ok(collected)
}

/// Run the 3-pass extraction pipeline over the collected files.
/// Pass 1: syntactic extraction per file.
/// Pass 2: cross-file type resolution.
/// Pass 3: symbolic evaluation and URI resolution.
fn run_extraction_pipeline(collected: &[(String, String, i64)]) -> EvaluatedIR {
    let paths: Vec<PathBuf> = collected.iter().map(|(name, ..)| name.into()).collect();
    let skipped = pipeline::third_party(&paths, &|path| {
        let mut files = collected.iter();
        files.find_map(|(name, text, _)| (Path::new(name) == path).then(|| text.clone()))
    });
    let mut file_records: Vec<_> = collected
        .iter()
        .filter(|(name, ..)| !skipped.contains(Path::new(name)))
        .filter_map(
            |(name, text, _)| match pipeline::dispatch_syntactic(text, name) {
                Ok(Some(record)) => Some(record),
                Ok(None) => None,
                Err(e) => {
                    warn!("Skipping {name}, Pass 1 error: {e}");
                    None
                }
            },
        )
        .collect();

    let texts: Vec<(String, String)> = collected
        .iter()
        .map(|(name, text, _)| (name.clone(), text.clone()))
        .collect();
    let scopes = pipeline::placeholders::scopes_in_memory(&texts);

    // TODO: Take external constants that are saved in db or supplied as JSON and put them here
    let external_constants = HashMap::new();
    let deployed = (&ScopedEnv::default(), &external_constants);
    pipeline::placeholders::bind_configuration(&mut file_records, &scopes);
    pipeline::placeholders::bind_clients(&mut file_records, &scopes, deployed);

    let project_ir = pipeline::build_project_ir(file_records);
    let per_file_attrs = pass_attr::resolve_all(&project_ir, &external_constants);
    let per_file_module_consts =
        pass_module::resolve_all(&project_ir, &external_constants, &per_file_attrs);
    let mut ir = pipeline::evaluate(
        &project_ir,
        &external_constants,
        &per_file_attrs,
        &per_file_module_consts,
    );
    pipeline::placeholders::resolve_message_edges(&mut ir, &scopes);
    ir
}

impl ExtractorRuntimeServiceImpl {
    /// Notify the manager (file records) and synthesizer (load trigger) after S3 storage.
    async fn notify_services(
        &self,
        identifier: ProcessFilesIdentifier,
        collected: &[(String, String, i64)],
        base_dir_path: &str,
    ) -> Result<(), ApiError> {
        for (file_name, _, file_size) in collected {
            if let Err(e) = self
                .manager_connector
                .send_file_record(PostFileRecord::new(
                    identifier.codebase_uuid,
                    file_name.clone(),
                    *file_size,
                ))
                .await
            {
                info!("Manager file record error for {file_name}: {e}");
            }
        }

        self.synthesizer_connector
            .send_load_info(identifier, base_dir_path)
            .await?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uploaded_third_party_code_is_not_extracted() {
        let library = "package mq\n\nfunc Library() {}\n";
        let files = [
            ("shop/go.mod", "module github.com/acme/shop\n"),
            ("shop/main.go", "package main\n\nfunc main() {}\n"),
            ("shop/vendor/modules.txt", "# github.com/lib/mq v1.0.0\n"),
            ("shop/vendor/github.com/lib/mq/mq.go", library),
        ];
        let collected = files.map(|(name, text)| (name.to_string(), text.to_string(), 0));
        let ir = run_extraction_pipeline(&collected);
        let names: Vec<_> = ir.callables.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["main"]);
    }
}
