docker stop 9router-rs
docker rm 9router-rs
docker build -t 9router-rs .
docker run -d --name 9router-rs -p 20228:20228 --env-file .env -v 9router-rs-data:/app/data 9router-rs
