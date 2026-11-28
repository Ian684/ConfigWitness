
from pydantic import Field
from pydantic_settings import BaseSettings

class Settings(BaseSettings):
    pool_size: int = Field(default=0, ge=1)
