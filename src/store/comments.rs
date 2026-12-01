//! What collaborators write about a project's experiments, kept as written, and how the
//! experimenter's agent handled each (`arc/comments.md`).

use super::*;

/// A comment as its writer left it, with how it was handled once it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredComment {
    pub id: String,
    pub project_id: String,
    /// The experiment it is about; one deleted since stays named by its id.
    pub experiment_id: Option<String>,
    /// The name its writer signed it with: attribution, not authentication.
    pub author: String,
    pub body: String,
    pub created_at: i64,
    pub ack: Option<CommentAck>,
}

/// How a comment was handled. Only the first is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentAck {
    pub at: i64,
    /// The experiment created or changed because of the comment.
    pub experiment_id: Option<String>,
    pub note: String,
}

const COLUMNS: &str = "id, project_id, experiment_id, author, body, created_at, \
                       acked_at, ack_experiment_id, ack_note";

fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredComment> {
    let acked_at: Option<i64> = row.get(6)?;
    let ack = match acked_at {
        Some(at) => Some(CommentAck {
            at,
            experiment_id: row.get(7)?,
            note: row.get::<_, Option<String>>(8)?.unwrap_or_default(),
        }),
        None => None,
    };
    Ok(StoredComment {
        id: row.get(0)?,
        project_id: row.get(1)?,
        experiment_id: row.get(2)?,
        author: row.get(3)?,
        body: row.get(4)?,
        created_at: row.get(5)?,
        ack,
    })
}

impl Store {
    /// Stores a new, unhandled comment; false when its id is taken.
    pub fn insert_comment(&self, comment: &StoredComment) -> Result<bool> {
        let inserted = self.conn.execute(
            "INSERT OR IGNORE INTO comments
                 (id, project_id, experiment_id, author, body, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                comment.id,
                comment.project_id,
                comment.experiment_id,
                comment.author,
                comment.body,
                comment.created_at
            ],
        )?;
        Ok(inserted == 1)
    }

    pub fn get_comment(&self, id: &str) -> Result<Option<StoredComment>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM comments WHERE id = ?1"),
                params![id],
                from_row,
            )
            .optional()?)
    }

    /// The newest `limit` of a project's comments, oldest first, optionally only those about
    /// `experiment_id` or still unhandled.
    pub fn list_comments(
        &self,
        project_id: &str,
        experiment_id: Option<&str>,
        unhandled_only: bool,
        limit: usize,
    ) -> Result<Vec<StoredComment>> {
        // A store opened read-only that no orx with comments has written holds none.
        let table: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'comments'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        if table.is_none() {
            return Ok(Vec::new());
        }
        let mut statement = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM comments
             WHERE project_id = ?1
               AND (?2 IS NULL OR experiment_id = ?2)
               AND (?3 = 0 OR acked_at IS NULL)
             ORDER BY created_at DESC, id DESC
             LIMIT ?4"
        ))?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = statement.query_map(
            params![project_id, experiment_id, unhandled_only, limit],
            from_row,
        )?;
        let mut comments = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        comments.reverse();
        Ok(comments)
    }

    /// Records how a comment was handled while it is still unhandled; false when it was
    /// handled already, or is gone.
    pub fn ack_comment(&self, id: &str, ack: &CommentAck) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE comments SET acked_at = ?2, ack_experiment_id = ?3, ack_note = ?4
             WHERE id = ?1 AND acked_at IS NULL",
            params![id, ack.at, ack.experiment_id, ack.note],
        )?;
        Ok(changed == 1)
    }
}
