use crate::sf_api::sf_api;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AsyncApexJobRow {
    pub id: String,
    pub job_type: String,
    pub status: String,
    pub apex_class: String,
    pub number_of_errors: String,
    pub extended_status: String,
    pub created_date: String,
}

pub fn parse_async_jobs_soql(res: &crate::harness_bridge::SoqlResultData) -> Vec<AsyncApexJobRow> {
    let col_idx = |name: &str| {
        res.columns
            .iter()
            .position(|c| c.eq_ignore_ascii_case(name))
    };
    let i_id = col_idx("Id");
    let i_type = col_idx("JobType");
    let i_status = col_idx("Status");
    let i_cls = col_idx("ApexClass.Name");
    let i_errs = col_idx("NumberOfErrors");
    let i_ext = col_idx("ExtendedStatus");
    let i_created = col_idx("CreatedDate");

    let get = |row: &[String], idx: Option<usize>| -> String {
        idx.and_then(|i| row.get(i))
            .cloned()
            .unwrap_or_default()
    };

    res.rows
        .iter()
        .map(|row| AsyncApexJobRow {
            id: get(row, i_id),
            job_type: get(row, i_type),
            status: get(row, i_status),
            apex_class: get(row, i_cls),
            number_of_errors: get(row, i_errs),
            extended_status: get(row, i_ext),
            created_date: get(row, i_created),
        })
        .collect()
}

pub fn fetch_async_apex_jobs(org: &str) -> Result<Vec<AsyncApexJobRow>, String> {
    let soql = "SELECT Id, JobType, Status, ApexClass.Name, NumberOfErrors, ExtendedStatus, CreatedDate FROM AsyncApexJob ORDER BY CreatedDate DESC LIMIT 40";
    let res = sf_api().soql_query(org, soql, false)?;
    Ok(parse_async_jobs_soql(&res))
}

pub fn abort_async_apex_job(org: &str, job_id: &str) -> Result<String, String> {
    let clean_id = job_id.trim();
    if clean_id.is_empty() || !clean_id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("Invalid AsyncApexJob Id".to_string());
    }
    let res = sf_api().execute_anonymous(org, &format!("System.abortJob('{clean_id}');"))?;
    if res.compiled && res.success {
        Ok(format!("Aborted job {clean_id}"))
    } else {
        Err(res
            .exception_message
            .or(res.compile_problem)
            .unwrap_or_else(|| "Failed to abort job".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness_bridge::SoqlResultData;

    #[test]
    fn parses_async_apex_job_rows() {
        let data = SoqlResultData {
            columns: vec![
                "Id".into(),
                "JobType".into(),
                "Status".into(),
                "ApexClass.Name".into(),
                "NumberOfErrors".into(),
                "ExtendedStatus".into(),
                "CreatedDate".into(),
            ],
            rows: vec![vec![
                "707000000000001AAA".into(),
                "Queueable".into(),
                "Failed".into(),
                "LeadSyncQueueable".into(),
                "1".into(),
                "CPU limit exceeded".into(),
                "2026-12-29T12:00:00Z".into(),
            ]],
            total_size: 1,
        };
        let parsed = parse_async_jobs_soql(&data);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].apex_class, "LeadSyncQueueable");
        assert_eq!(parsed[0].status, "Failed");
    }
}
