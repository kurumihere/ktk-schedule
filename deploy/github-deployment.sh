#!/usr/bin/env bash

record_deployment() (
  local repository=$1 commit=$2 environment=$3 url=$4
  shift 4
  local deployments="repos/$repository/deployments" deployment
  local -a url_field=()
  if [[ -n $url ]]; then
    url_field=(-f "environment_url=$url")
  fi

  if ! deployment=$(GH_PROMPT_DISABLED=1 gh api "$deployments" --method POST \
    -f "ref=$commit" -f "environment=$environment" \
    -F auto_merge=false -F 'required_contexts[]' -F production_environment=true --jq '.id'); then
    printf 'Could not start GitHub deployment history for %s.\n' "$environment" >&2
    "$@"
    exit "$?"
  fi

  update_status() {
    GH_PROMPT_DISABLED=1 gh api "$deployments/$deployment/statuses" --method POST \
      -f "state=$1" "${url_field[@]}" --silent ||
      printf 'Could not record GitHub deployment %s as %s.\n' "$deployment" "$1" >&2
  }

  finish_deployment() {
    local result=$?
    trap - EXIT
    if (( result == 0 )); then
      update_status success
    else
      update_status failure
    fi
    exit "$result"
  }

  trap finish_deployment EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM
  printf 'GitHub deployment %s (%s)\n' "$deployment" "$environment"
  update_status in_progress

  "$@"
  exit "$?"
)
