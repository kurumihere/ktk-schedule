use crate::{
    app::{App, CallbackOutcome, command, failure, login_failure, login_required, parse_group_id},
    model::*,
    render,
    storage::Account,
};
use anyhow::{Result, anyhow};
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
        app.send(id, render::LOGIN_FIRST).await?;
    }
    Ok(a)
}

mod callbacks;
mod commands;
mod inline;
mod keyboard;

pub use callbacks::handle_callback;
pub use commands::{handle_message, set_commands};
pub use inline::{InlineRequest, InlineSubgroup, handle_inline, inline_request};
pub use keyboard::{schedule_keyboard, week_keyboard};
