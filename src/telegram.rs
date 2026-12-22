//! Telegram update dispatch, access checks and user-facing error handling.

use crate::{
    app::{App, CallbackOutcome, command, login_failure, login_required, parse_group_id},
    model::*,
    render,
    storage::Account,
};
use anyhow::Result;
use chrono::NaiveDate;
use chrono_tz::Tz;
use futures::{StreamExt, stream};
use std::sync::Arc;
use teloxide::{
    prelude::*,
    types::{
        BotCommand, BotCommandScope, InlineKeyboardButton as Button,
        InlineKeyboardMarkup as Keyboard, InlineQuery, InlineQueryResult, InlineQueryResultArticle,
        InlineQueryResultsButton, InlineQueryResultsButtonKind, InputFile, InputMessageContent,
        InputMessageContentText, MessageId,
    },
};

fn button(text: impl Into<String>, data: impl Into<String>) -> Button {
    Button::callback(text, data)
}

/// Require a direct chat whose identifier matches the sender.
fn private(message: &Message) -> bool {
    message.chat.is_private()
        && message
            .from
            .as_ref()
            .is_some_and(|u| u.id.0 as i64 == message.chat.id.0)
}

/// The bot owner, in a private chat: statistics and broadcasts never surface in groups.
fn owner(app: &App, message: &Message) -> bool {
    app.config.owner_id > 0 && private(message) && message.chat.id.0 == app.config.owner_id
}

async fn account(app: &App, id: i64) -> Result<Option<Account>> {
    let a = app.storage.account(id).await?;
    if a.is_none() {
        app.send(id, crate::messages::LOGIN_FIRST).await?;
    }
    Ok(a)
}

/// Suppress follow-up replies after throttling or a permanent delivery failure.
pub(crate) fn delivery_blocked(error: &anyhow::Error) -> bool {
    use teloxide::{ApiError, RequestError};
    matches!(
        error.downcast_ref::<RequestError>(),
        Some(
            RequestError::RetryAfter(_)
                | RequestError::Api(ApiError::BotBlocked | ApiError::UserDeactivated)
        )
    )
}

/// Bound handler execution and translate failures into at most one fallback reply.
async fn run_handler(
    app: &App,
    id: i64,
    deadline: std::time::Duration,
    work: impl Future<Output = Result<()>>,
    fallback: &'static str,
) -> Result<()> {
    let result = tokio::select! {
        _ = app.cancel.cancelled() => return Ok(()),
        result = tokio::time::timeout(deadline, work) => result,
    };
    let reply = match result {
        Ok(Ok(())) => return Ok(()),
        Ok(Err(error)) if delivery_blocked(&error) => return Ok(()),
        Ok(Err(error)) if login_required(&error) => crate::messages::LOGIN_AGAIN,
        Ok(Err(error)) if crate::workspace::unauthorized(&error) => crate::messages::NO_ACCESS,
        Ok(Err(error)) => {
            tracing::warn!(chat_id = id, %error, "telegram handler failed");
            fallback
        }
        Err(_) => crate::messages::TIMEOUT,
    };
    if let Err(error) = app.send(id, reply).await
        && !delivery_blocked(&error)
    {
        tracing::warn!(chat_id = id, %error, "could not send error message");
    }
    Ok(())
}

mod callbacks;
mod commands;
mod inline;
mod keyboard;
mod menu;

pub use callbacks::handle_callback;
pub use commands::{handle_message, set_commands};
pub use inline::{InlineRequest, InlineSubgroup, handle_inline, inline_request};
pub use keyboard::{schedule_keyboard, week_keyboard};
